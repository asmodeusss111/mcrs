use std::collections::{BTreeMap, HashMap};

use glam::Vec3;
use mcrs_minecraft_entity_animation::{
    ChannelSampling, EntityAnimation, EntityQuery, Pose, PoseBinding, PropertyDeclarations,
    QuerySource,
};
use mcrs_minecraft_entity_gpu::FrameUniform;
use mcrs_minecraft_entity_library::{
    CULL_VALID, Capacities, CullRecord, EntityLibrary, EntityPack, InputFrame, MAX_LAYERS,
    StateRecord, TickRecord, f16_up, input_record,
};
use mcrs_minecraft_entity_view::{EntityViews, Freshness, SlotArena};
use mcrs_molang::Value;
use mcrs_molang_vm::ScalarVm;
use wgpu::CommandEncoderDescriptor;

use super::pose_parity::{CaseQueries, DrawnLayer, Inputs, PoseCase, Slot, TICK, compare_with_cpu};
use crate::support;

struct MolangInputCase {
    name: &'static str,
    entity: &'static str,
    geometry: &'static str,
    animations: &'static str,
    drawn_geometries: &'static [usize],
    ticks: &'static [f32],
    walk_speed: f32,
}

const MOLANG_INPUT_CASES: [MolangInputCase; 24] = [
    MolangInputCase {
        name: "pure_variables",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:vars","geometry":{"default":"geometry.vars"},"textures":{"default":"t"},"animations":{"a":"animation.vars.a"},"scripts":{"initialize":["v.bias = 12.5;"],"pre_animation":["v.swing = q.modified_move_speed * 20.0;"],"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.vars","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.vars.a":{"loop":true,"bones":{"root":{"rotation":["v.bias + v.unset + q.life_time * 0.0","v.swing",0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 10.0],
        walk_speed: 0.5,
    },
    MolangInputCase {
        name: "state_channels_mixed_and_write",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:state","geometry":{"default":"geometry.state"},"textures":{"default":"t"},"animations":{"pure":"animation.state.pure","mix":"animation.state.mix","reader":"animation.state.reader"},"scripts":{"animate":["pure","mix","reader"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.state","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.state.pure":{"loop":true,"bones":{"root":{"rotation":["10 + q.life_time * 0.0",0,0]}}},"animation.state.mix":{"loop":true,"bones":{"root":{"rotation":["(v.unset ?? 5) + math.sqrt(q.life_time - 2.0) * 0.0 + this * 0.5","q.modified_move_speed * 30.0","v.shared = 14.0; return 2.0;"],"scale":["v.unset ?? 1.25",1,1]}}},"animation.state.reader":{"loop":true,"bones":{"root":{"rotation":[0,"v.shared",0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 20.0],
        walk_speed: 0.4,
    },
    MolangInputCase {
        name: "non_finite_state_rotation_and_scale",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:nonfinite","geometry":{"default":"geometry.nf"},"textures":{"default":"t"},"animations":{"a":"animation.nf.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.nf","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.nf.a":{"loop":true,"bones":{"root":{"rotation":["math.sqrt(q.life_time - 10.0) + 0.0",0,0],"scale":["math.sqrt(q.life_time - 10.0)",1,1]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 40.0, 220.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "start_and_loop_delays",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:delay","geometry":{"default":"geometry.delay"},"textures":{"default":"t"},"animations":{"s":"animation.delay.s","l":"animation.delay.l"},"scripts":{"animate":["s","l"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.delay","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.delay.s":{"loop":true,"animation_length":1.0,"start_delay":"0.25 + q.modified_move_speed * 0.5","bones":{"root":{"rotation":{"0.0":[0,0,0],"1.0":[40,0,0]}}}},"animation.delay.l":{"loop":true,"animation_length":1.0,"loop_delay":0.5,"bones":{"root":{"rotation":{"0.0":[0,15,0],"1.0":[0,55,0]}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 4.0, 12.0, 22.0, 28.0, 36.0, 42.0],
        walk_speed: 0.5,
    },
    MolangInputCase {
        name: "constant_weight_time_update_expression",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:time_expr","geometry":{"default":"geometry.te"},"textures":{"default":"t"},"animations":{"a":"animation.te.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.te","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.te.a":{"loop":true,"animation_length":2.0,"anim_time_update":"q.anim_time + q.delta_time * 1.5","bones":{"root":{"rotation":{"0.0":[0,0,0],"2.0":[0,0,60]}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 10.0, 25.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "catmullrom_mixed_override_once_and_hold",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:catmull","geometry":{"default":"geometry.cm"},"textures":{"default":"t"},"animations":{"base":"animation.cm.base","ov":"animation.cm.ov","hold":"animation.cm.hold"},"scripts":{"animate":["base","ov","hold"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.cm","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.cm.base":{"loop":false,"animation_length":1.0,"bones":{"root":{"rotation":[12,0,0]}}},"animation.cm.ov":{"loop":true,"override_previous_animation":true,"animation_length":1.0,"bones":{"root":{"rotation":{"0.0":{"post":["v.unset ?? 2.0","q.modified_move_speed * 20.0",0],"lerp_mode":"catmullrom"},"0.5":{"post":["v.unset ?? 10.0","q.modified_move_speed * 40.0",5],"lerp_mode":"catmullrom"},"1.0":{"post":["v.unset ?? 2.0","q.modified_move_speed * 20.0",0],"lerp_mode":"catmullrom"}}}}},"animation.cm.hold":{"loop":"hold_on_last_frame","animation_length":0.5,"bones":{"root":{"position":{"0.0":[0,0,0],"0.5":[0,2,0]}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 5.0, 15.0, 25.0],
        walk_speed: 0.5,
    },
    MolangInputCase {
        name: "clip_time_reads_a_variable_written_later",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:clip_time_reads_a_variable_written_later","geometry":{"default":"geometry.clip_time_reads_a_variable_written_later"},"textures":{"default":"t"},"animations":{"a":"animation.clip_time_reads_a_variable_written_later.a","b":"animation.clip_time_reads_a_variable_written_later.b"},"scripts":{"pre_animation":["v.t = q.life_time;"],"animate":["a",{"b":"v.t = 0; return 1;"}]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.clip_time_reads_a_variable_written_later","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.clip_time_reads_a_variable_written_later.a":{"loop":true,"animation_length":4.0,"anim_time_update":"v.t","bones":{"root":{"rotation":{"0.0":[0,0,0],"4.0":[80,0,0]}}}},"animation.clip_time_reads_a_variable_written_later.b":{"loop":true,"bones":{"root":{"position":[0,1,0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 20.0, 50.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "non_finite_variable_in_scale",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:non_finite_variable_in_scale","geometry":{"default":"geometry.non_finite_variable_in_scale"},"textures":{"default":"t"},"animations":{"a":"animation.non_finite_variable_in_scale.a"},"scripts":{"pre_animation":["v.s = math.sqrt(q.life_time - 10);"],"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.non_finite_variable_in_scale","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.non_finite_variable_in_scale.a":{"loop":true,"bones":{"root":{"scale":"v.s"}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 280.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "non_finite_blend_weight",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:non_finite_blend_weight","geometry":{"default":"geometry.non_finite_blend_weight"},"textures":{"default":"t"},"animations":{"a":"animation.non_finite_blend_weight.a","b":"animation.non_finite_blend_weight.b"},"scripts":{"animate":["a","b"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.non_finite_blend_weight","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.non_finite_blend_weight.a":{"loop":true,"blend_weight":"math.sqrt(q.life_time - 5)","bones":{"root":{"rotation":[30,0,0]}}},"animation.non_finite_blend_weight.b":{"loop":true,"bones":{"root":{"rotation":["this * 0.5 + (v.unset ?? 5)",0,0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 120.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "rotation_relative_to_entity",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:rotation_relative_to_entity","geometry":{"default":"geometry.rotation_relative_to_entity"},"textures":{"default":"t"},"animations":{"a":"animation.rotation_relative_to_entity.a","b":"animation.rotation_relative_to_entity.b"},"scripts":{"animate":["a","b"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.rotation_relative_to_entity","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"cubes":[{"origin":[-1,0,-1],"size":[2,8,2],"uv":[0,0]}]},{"name":"head","parent":"root","pivot":[0,8,1],"cubes":[{"origin":[-1,8,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.rotation_relative_to_entity.a":{"loop":true,"bones":{"root":{"rotation":[40,0,20],"position":[1,2,0]}}},"animation.rotation_relative_to_entity.b":{"loop":true,"bones":{"head":{"relative_to":{"rotation":"entity"},"rotation":[10,"q.life_time * 10",0],"position":[0,1,0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 40.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "anim_time_runs_past_a_held_clip",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:anim_time_runs_past_a_held_clip","geometry":{"default":"geometry.anim_time_runs_past_a_held_clip.default"},"textures":{"default":"t"},"animations":{"clock":"animation.anim_time_runs_past_a_held_clip.clock","update":"animation.anim_time_runs_past_a_held_clip.update"},"scripts":{"animate":["clock","update"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.anim_time_runs_past_a_held_clip.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.anim_time_runs_past_a_held_clip.clock":{"loop":"hold_on_last_frame","animation_length":0.5,"bones":{"root":{"rotation":["q.anim_time * 10",0,0]}}},"animation.anim_time_runs_past_a_held_clip.update":{"loop":"hold_on_last_frame","animation_length":0.5,"anim_time_update":"q.anim_time + q.delta_time","bones":{"root":{"rotation":[0,"q.anim_time * 10",0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 30.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "empty_channels_keep_the_bone",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:empty_channels_keep_the_bone","geometry":{"default":"geometry.empty_channels_keep_the_bone.default"},"textures":{"default":"t"},"animations":{"a":"animation.empty_channels_keep_the_bone.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.empty_channels_keep_the_bone.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.empty_channels_keep_the_bone.a":{"loop":true,"bones":{"root":{"rotation":[25,0,0],"position":{},"scale":{}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "non_finite_constants",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:non_finite_constants","geometry":{"default":"geometry.non_finite_constants.default"},"textures":{"default":"t"},"animations":{"a":"animation.non_finite_constants.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.non_finite_constants.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.non_finite_constants.a":{"loop":true,"bones":{"root":{"rotation":["math.sqrt(-1)",20,0],"scale":[1,"math.exp(100)",1]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "non_finite_constant_weight",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:non_finite_constant_weight","geometry":{"default":"geometry.non_finite_constant_weight.default"},"textures":{"default":"t"},"animations":{"a":"animation.non_finite_constant_weight.a","b":"animation.non_finite_constant_weight.b"},"scripts":{"animate":["a","b"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.non_finite_constant_weight.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.non_finite_constant_weight.a":{"loop":true,"bones":{"root":{"rotation":[25,0,0]}}},"animation.non_finite_constant_weight.b":{"loop":true,"blend_weight":"math.exp(100)","bones":{"root":{"rotation":[30,0,0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "this_of_the_drawn_geometry",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:this_of_the_drawn_geometry","geometry":{"default":"geometry.this_of_the_drawn_geometry.default","other":"geometry.this_of_the_drawn_geometry.other"},"textures":{"default":"t"},"animations":{"a":"animation.this_of_the_drawn_geometry.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.this_of_the_drawn_geometry.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[10,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]},{"description":{"identifier":"geometry.this_of_the_drawn_geometry.other","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[50,30,-20],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.this_of_the_drawn_geometry.a":{"loop":true,"bones":{"root":{"rotation":["q.life_time - this","this * 0.5","(v.unset ?? 5) - this"]}}}}}"#,
        drawn_geometries: &[1],
        ticks: &[0.0, 20.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "a_channel_counts_the_frames",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:a_channel_counts_the_frames","geometry":{"default":"geometry.a_channel_counts_the_frames.default"},"textures":{"default":"t"},"animations":{"a":"animation.a_channel_counts_the_frames.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.a_channel_counts_the_frames.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.a_channel_counts_the_frames.a":{"loop":true,"bones":{"root":{"rotation":["v.n = v.n + 7; return v.n;",0,0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 10.0, 20.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "this_of_the_first_drawn_layer_that_has_the_bone",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:this_of_the_first_drawn_layer_that_has_the_bone","geometry":{"default":"geometry.this_of_the_first_drawn_layer_that_has_the_bone.default","other":"geometry.this_of_the_first_drawn_layer_that_has_the_bone.other"},"textures":{"default":"t"},"animations":{"a":"animation.this_of_the_first_drawn_layer_that_has_the_bone.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.this_of_the_first_drawn_layer_that_has_the_bone.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[10,20,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]},{"description":{"identifier":"geometry.this_of_the_first_drawn_layer_that_has_the_bone.other","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[50,30,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"arm","pivot":[0,4,0],"rotation":[25,35,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.this_of_the_first_drawn_layer_that_has_the_bone.a":{"loop":true,"bones":{"root":{"rotation":["(v.unset ?? 5) - this","q.life_time - this",0]},"arm":{"rotation":["(v.unset ?? 5) - this","q.life_time - this",0]}}}}}"#,
        drawn_geometries: &[0, 1],
        ticks: &[0.0, 20.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "six_keyframed_clips_with_an_input_record",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:six_keyframed_clips_with_an_input_record","geometry":{"default":"geometry.six_keyframed_clips_with_an_input_record.default"},"textures":{"default":"t"},"animations":{"a":"animation.six_keyframed_clips_with_an_input_record.a","b":"animation.six_keyframed_clips_with_an_input_record.b","c":"animation.six_keyframed_clips_with_an_input_record.c","d":"animation.six_keyframed_clips_with_an_input_record.d","e":"animation.six_keyframed_clips_with_an_input_record.e","f":"animation.six_keyframed_clips_with_an_input_record.f"},"scripts":{"animate":["a","b","c","d","e","f"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.six_keyframed_clips_with_an_input_record.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.six_keyframed_clips_with_an_input_record.a":{"loop":true,"start_delay":0.25,"animation_length":1.0,"bones":{"root":{"rotation":{"0.0":[0,0,0],"1.0":[10,0,0]}}}},"animation.six_keyframed_clips_with_an_input_record.b":{"loop":true,"animation_length":1.5,"bones":{"root":{"rotation":{"0.0":[0,0,0],"1.5":[0,10,0]}}}},"animation.six_keyframed_clips_with_an_input_record.c":{"loop":false,"animation_length":2.0,"bones":{"root":{"rotation":{"0.0":[0,0,0],"2.0":[0,0,10]}}}},"animation.six_keyframed_clips_with_an_input_record.d":{"loop":"hold_on_last_frame","animation_length":0.5,"bones":{"root":{"rotation":{"0.0":[0,0,0],"0.5":[15,0,0]}}}},"animation.six_keyframed_clips_with_an_input_record.e":{"loop":true,"animation_length":2.5,"bones":{"root":{"rotation":{"0.0":[0,0,0],"2.5":[0,15,0]}}}},"animation.six_keyframed_clips_with_an_input_record.f":{"loop":true,"animation_length":3.0,"bones":{"root":{"rotation":{"0.0":[0,0,0],"3.0":[0,0,15]}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 7.0, 25.0, 50.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "non_finite_query_in_scale_and_clip_time",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:non_finite_query_in_scale_and_clip_time","geometry":{"default":"geometry.non_finite_query_in_scale_and_clip_time.default"},"textures":{"default":"t"},"animations":{"a":"animation.non_finite_query_in_scale_and_clip_time.a","b":"animation.non_finite_query_in_scale_and_clip_time.b"},"scripts":{"animate":["a","b"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.non_finite_query_in_scale_and_clip_time.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.non_finite_query_in_scale_and_clip_time.a":{"loop":true,"bones":{"root":{"scale":"q.ground_speed"}}},"animation.non_finite_query_in_scale_and_clip_time.b":{"loop":true,"animation_length":4.0,"anim_time_update":"q.ground_speed + 1.0","bones":{"root":{"rotation":{"0.0":[20,0,0],"4.0":[60,0,0]}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 20.0, 40.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "one_expression_counts_once_for_the_vector",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:one_expression_counts_once_for_the_vector","geometry":{"default":"geometry.one_expression_counts_once_for_the_vector.default"},"textures":{"default":"t"},"animations":{"a":"animation.one_expression_counts_once_for_the_vector.a"},"scripts":{"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.one_expression_counts_once_for_the_vector.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.one_expression_counts_once_for_the_vector.a":{"loop":true,"bones":{"root":{"scale":"v.n = v.n + 0.5; return 1.0 + v.n;","position":{"0.0":"v.p = v.p + 1; return v.p;","1.0":["q.life_time",2,"v.p"]}}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 10.0, 20.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "this_in_one_expression_is_the_value_of_each_axis",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:this_in_one_expression_is_the_value_of_each_axis","geometry":{"default":"geometry.this_in_one_expression_is_the_value_of_each_axis.default"},"textures":{"default":"t"},"animations":{"base":"animation.this_in_one_expression_is_the_value_of_each_axis.base","a":"animation.this_in_one_expression_is_the_value_of_each_axis.a","b":"animation.this_in_one_expression_is_the_value_of_each_axis.b"},"scripts":{"animate":["base","a","b"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.this_in_one_expression_is_the_value_of_each_axis.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.this_in_one_expression_is_the_value_of_each_axis.base":{"loop":true,"bones":{"root":{"rotation":[5,10,15],"scale":[1.5,2,2.5]}}},"animation.this_in_one_expression_is_the_value_of_each_axis.a":{"loop":true,"bones":{"root":{"rotation":"this * 0.5 + (v.unset ?? 5)","scale":"(v.unset ?? 1) + this * 0.1"}}},"animation.this_in_one_expression_is_the_value_of_each_axis.b":{"loop":true,"bones":{"root":{"rotation":"q.life_time - this * 0.5","position":"q.life_time * 3"}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 20.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "a_rig_reads_more_than_forty_values",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:a_rig_reads_more_than_forty_values","geometry":{"default":"geometry.a_rig_reads_more_than_forty_values.default"},"textures":{"default":"t"},"animations":{"a":"animation.a_rig_reads_more_than_forty_values.a"},"scripts":{"pre_animation":["v.a = q.life_time + 1; v.s = 1.25;"],"animate":["a"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.a_rig_reads_more_than_forty_values.default","texture_width":16,"texture_height":16},"bones":[{"name":"b0","pivot":[0,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b1","pivot":[0,1,0],"cubes":[{"origin":[-1,1,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b2","pivot":[0,2,0],"cubes":[{"origin":[-1,2,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b3","pivot":[0,3,0],"cubes":[{"origin":[-1,3,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b4","pivot":[0,4,0],"cubes":[{"origin":[-1,4,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b5","pivot":[0,5,0],"cubes":[{"origin":[-1,5,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b6","pivot":[0,6,0],"cubes":[{"origin":[-1,6,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b7","pivot":[0,7,0],"cubes":[{"origin":[-1,7,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b8","pivot":[0,8,0],"cubes":[{"origin":[-1,8,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b9","pivot":[0,9,0],"cubes":[{"origin":[-1,9,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b10","pivot":[0,10,0],"cubes":[{"origin":[-1,10,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b11","pivot":[0,11,0],"cubes":[{"origin":[-1,11,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b12","pivot":[0,12,0],"cubes":[{"origin":[-1,12,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b13","pivot":[0,13,0],"cubes":[{"origin":[-1,13,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b14","pivot":[0,14,0],"cubes":[{"origin":[-1,14,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"b15","pivot":[0,15,0],"cubes":[{"origin":[-1,15,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.a_rig_reads_more_than_forty_values.a":{"loop":true,"bones":{"b0":{"rotation":["v.a * 0","v.a + 0","(v.unset ?? 1) * 0"],"position":["(v.unset ?? 2) * 0",0,"(v.unset ?? 3) + 0"],"scale":"v.s + 0"},"b1":{"rotation":["v.a * 1","v.a + 1","(v.unset ?? 1) * 1"],"position":["(v.unset ?? 2) * 1",0,"(v.unset ?? 3) + 1"],"scale":"v.s + 1"},"b2":{"rotation":["v.a * 2","v.a + 2","(v.unset ?? 1) * 2"],"position":["(v.unset ?? 2) * 2",0,"(v.unset ?? 3) + 2"],"scale":"v.s + 2"},"b3":{"rotation":["v.a * 3","v.a + 3","(v.unset ?? 1) * 3"],"position":["(v.unset ?? 2) * 3",0,"(v.unset ?? 3) + 3"],"scale":"v.s + 0"},"b4":{"rotation":["v.a * 4","v.a + 4","(v.unset ?? 1) * 4"],"position":["(v.unset ?? 2) * 4",0,"(v.unset ?? 3) + 4"],"scale":"v.s + 1"},"b5":{"rotation":["v.a * 5","v.a + 5","(v.unset ?? 1) * 5"],"position":["(v.unset ?? 2) * 5",0,"(v.unset ?? 3) + 5"],"scale":"v.s + 2"},"b6":{"rotation":["v.a * 6","v.a + 6","(v.unset ?? 1) * 6"],"position":["(v.unset ?? 2) * 6",0,"(v.unset ?? 3) + 6"],"scale":"v.s + 0"},"b7":{"rotation":["v.a * 7","v.a + 7","(v.unset ?? 1) * 7"],"position":["(v.unset ?? 2) * 7",0,"(v.unset ?? 3) + 7"],"scale":"v.s + 1"},"b8":{"rotation":["v.a * 8","v.a + 8","(v.unset ?? 1) * 8"],"position":["(v.unset ?? 2) * 8",0,"(v.unset ?? 3) + 8"],"scale":"v.s + 2"},"b9":{"rotation":["v.a * 9","v.a + 9","(v.unset ?? 1) * 9"],"position":["(v.unset ?? 2) * 9",0,"(v.unset ?? 3) + 9"],"scale":"v.s + 0"},"b10":{"rotation":["v.a * 10","v.a + 10","(v.unset ?? 1) * 10"],"position":["(v.unset ?? 2) * 10",0,"(v.unset ?? 3) + 10"],"scale":"v.s + 1"},"b11":{"rotation":["v.a * 11","v.a + 11","(v.unset ?? 1) * 11"],"position":["(v.unset ?? 2) * 11",0,"(v.unset ?? 3) + 11"],"scale":"v.s + 2"},"b12":{"rotation":["v.a * 12","v.a + 12","(v.unset ?? 1) * 12"],"position":["(v.unset ?? 2) * 12",0,"(v.unset ?? 3) + 12"],"scale":"v.s + 0"},"b13":{"rotation":["v.a * 13","v.a + 13","(v.unset ?? 1) * 13"],"position":["(v.unset ?? 2) * 13",0,"(v.unset ?? 3) + 13"],"scale":"v.s + 1"},"b14":{"rotation":["v.a * 14","v.a + 14","(v.unset ?? 1) * 14"],"position":["(v.unset ?? 2) * 14",0,"(v.unset ?? 3) + 14"],"scale":"v.s + 2"},"b15":{"rotation":["v.a * 15","v.a + 15","(v.unset ?? 1) * 15"],"position":["(v.unset ?? 2) * 15",0,"(v.unset ?? 3) + 15"],"scale":"v.s + 0"}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 20.0],
        walk_speed: 0.0,
    },
    MolangInputCase {
        name: "this_of_a_cpu_channel_adds_the_gpu_channels_before_it",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:this_of_a_cpu_channel_adds_the_gpu_channels_before_it","geometry":{"default":"geometry.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.default"},"textures":{"default":"t"},"animations":{"a":"animation.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.a","b":"animation.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.b","c":"animation.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.c"},"scripts":{"animate":["a","b","c"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[10,20,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"arm","pivot":[0,2,0],"cubes":[{"origin":[-1,2,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.a":{"loop":true,"bones":{"root":{"rotation":["q.life_time * 10","q.modified_move_speed * 30",0],"position":["q.life_time * 3",0,0]},"arm":{"rotation":["q.life_time * 40",0,0]}}},"animation.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.b":{"loop":true,"bones":{"arm":{"position":[0,"q.life_time",0]},"root":{"rotation":["(v.unset ?? 5) + this","(v.unset ?? 2) - this * 0.5",0]}}},"animation.this_of_a_cpu_channel_adds_the_gpu_channels_before_it.c":{"loop":true,"bones":{"root":{"rotation":["q.life_time * 5",0,0],"position":["(v.unset ?? 1) + this * 0.5",0,0]}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 10.0, 20.0],
        walk_speed: 0.5,
    },
    MolangInputCase {
        name: "this_of_a_cpu_channel_after_an_override",
        entity: r#"{"minecraft:client_entity":{"description":{"identifier":"test:this_of_a_cpu_channel_after_an_override","geometry":{"default":"geometry.this_of_a_cpu_channel_after_an_override.default"},"textures":{"default":"t"},"animations":{"a":"animation.this_of_a_cpu_channel_after_an_override.a","b":"animation.this_of_a_cpu_channel_after_an_override.b","c":"animation.this_of_a_cpu_channel_after_an_override.c"},"scripts":{"animate":["a","b","c"]},"render_controllers":["controller.render.t"]}}}"#,
        geometry: r#"{"format_version":"1.12.0","minecraft:geometry":[{"description":{"identifier":"geometry.this_of_a_cpu_channel_after_an_override.default","texture_width":16,"texture_height":16},"bones":[{"name":"root","pivot":[0,4,0],"rotation":[10,20,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},{"name":"arm","pivot":[0,2,0],"cubes":[{"origin":[-1,2,-1],"size":[2,2,2],"uv":[0,0]}]}]}]}"#,
        animations: r#"{"format_version":"1.8.0","animations":{"animation.this_of_a_cpu_channel_after_an_override.a":{"loop":true,"bones":{"root":{"rotation":["q.life_time * 10",25,0],"position":["q.life_time * 3",4,0],"scale":1.5}}},"animation.this_of_a_cpu_channel_after_an_override.b":{"loop":true,"override_previous_animation":true,"bones":{"root":{"position":[0,"q.life_time * 2",0]}}},"animation.this_of_a_cpu_channel_after_an_override.c":{"loop":true,"bones":{"root":{"rotation":["(v.unset ?? 5) + this * 0.5","(v.unset ?? 5) + this",0],"position":["(v.unset ?? 1) + this","(v.unset ?? 1) + this",0],"scale":"(v.unset ?? 1) + this * 0.1"}}}}}"#,
        drawn_geometries: &[0],
        ticks: &[0.0, 10.0, 20.0],
        walk_speed: 0.5,
    },
];

const MOLANG_INPUT_CONTROLLER: &str = r#"{"render_controllers":{"controller.render.t":{"geometry":"Geometry.default","textures":["Texture.default"]}}}"#;

struct TickInput<'a> {
    case: &'a MolangInputCase,
    entity: &'a mcrs_minecraft_entity_library::PackEntity,
    inputs: Inputs,
    layers: Vec<DrawnLayer>,
    age_tick: f32,
}

struct MolangQueries<'a>(CaseQueries<'a>);

impl QuerySource for MolangQueries<'_> {
    fn query(&self, query: EntityQuery) -> Option<Value> {
        if query != EntityQuery::GroundSpeed {
            return self.0.query(query);
        }
        Some(Value::Number(match self.0.inputs.age_ticks {
            ..20.0 => 1.5,
            ..40.0 => f32::INFINITY,
            _ => f32::NAN,
        }))
    }
}

#[test]
fn the_gpu_pose_matches_cpu_for_variables_state_channels_and_delays() {
    let Some(gpu) = support::Gpu::new() else {
        panic!("no adapter: the GPU pose parity needs a GPU");
    };
    for case in &MOLANG_INPUT_CASES {
        assert_molang_input_case(&gpu, case);
    }
}

fn assert_molang_input_case(gpu: &support::Gpu, case: &MolangInputCase) {
    let pack = EntityPack::load(
        [
            ("entity/case.entity.json", case.entity),
            ("geometry/case.json", case.geometry),
            ("animations/case.animation.json", case.animations),
            ("render_controllers/case.json", MOLANG_INPUT_CONTROLLER),
        ],
        &PropertyDeclarations::default(),
    );
    assert!(
        pack.diagnostics.is_empty(),
        "{}: {:?}",
        case.name,
        pack.diagnostics
    );
    let library = EntityLibrary::build(&pack.sources(), &[support::white_texture()], 2048);
    let tables = &library.definitions[0];
    assert!(
        tables.program.is_ok(),
        "{}: {:?}",
        case.name,
        tables.program
    );
    let entity = &pack.entities[0];
    let geometry = |index: usize| entity.geometries[index].as_ref().unwrap();
    let rest = |bone: usize| {
        let name = &entity.rig.bones[bone];
        case.drawn_geometries
            .iter()
            .flat_map(|index| &geometry(*index).bones)
            .find(|bone| bone.name.eq_ignore_ascii_case(name))
            .map_or(Vec3::ZERO, |bone| bone.file_rotation)
    };
    let mut reference = EntityAnimation::new(&entity.rig, 0);
    let mut animation = reference.clone();
    let mut vm = ScalarVm::new();
    let mut pose = Pose::new(&entity.rig);
    let capacities = Capacities::for_cap(&library, 16);
    let mut entity_gpu = gpu.entity_gpu(&library, capacities, 16);
    for &age_tick in case.ticks {
        let inputs = Inputs {
            walk_position: 0.0,
            walk_speed: f64::from(case.walk_speed),
            head_yaw_degrees: 0.0,
            head_pitch_degrees: 0.0,
            age_ticks: f64::from(age_tick),
            swimming: false,
            clip_start_ticks: BTreeMap::new(),
            player: None,
        };
        let queries = MolangQueries(CaseQueries { inputs: &inputs });
        reference.update(&entity.rig, &mut vm, age_tick, &queries);
        let sampling = ChannelSampling {
            rest,
            samples: |_, _, _| true,
        };
        reference.sample_channels(&entity.rig, &mut vm, sampling, &mut pose, |_, _, _, _| {});
        let layers = case
            .drawn_geometries
            .iter()
            .map(|&index| DrawnLayer {
                geometry: index,
                reference: PoseBinding::new(&entity.rig, geometry(index))
                    .model_transforms(geometry(index), &pose),
            })
            .collect();
        animation.update(&entity.rig, &mut vm, age_tick, &queries);
        let tick = TickInput {
            case,
            entity,
            inputs,
            layers,
            age_tick,
        };
        assert_case_tick(
            gpu,
            &library,
            capacities,
            &mut entity_gpu,
            &mut animation,
            tick,
        );
    }
}

fn assert_case_tick(
    gpu: &support::Gpu,
    library: &EntityLibrary,
    capacities: Capacities,
    entity_gpu: &mut mcrs_minecraft_entity_gpu::EntityGpu,
    animation: &mut EntityAnimation,
    tick: TickInput<'_>,
) {
    let tables = &library.definitions[0];
    let mut arena = SlotArena::new();
    arena.set_input_values(library.input_values());
    let slot = arena.allocate();
    let program = tables.program.as_ref().unwrap();
    let uses_input = program.inputs.is_used();
    let mut layers = [[0; 2]; MAX_LAYERS];
    for (layer, &geometry) in layers.iter_mut().zip(tick.case.drawn_geometries) {
        *layer = [tables.models[geometry].unwrap(), 0];
    }
    let state = StateRecord {
        definition: 0,
        layer_mask: (1 << tick.case.drawn_geometries.len()) - 1,
        layers,
        hurt_start: -1e9,
        scale: f16_up(1.0),
        section: u32::MAX,
        clock_offset: TICK as i32 - tick.age_tick as i32,
        input: if uses_input { slot } else { u32::MAX },
        ..StateRecord::default()
    };
    if uses_input {
        let mut record = Vec::new();
        input_record(
            InputFrame {
                layout: &program.inputs,
                rig: &tick.entity.rig,
                state: &state,
                clock: tick.age_tick,
            },
            animation,
            &mut ScalarVm::new(),
            &mut Pose::new(&tick.entity.rig),
            &mut record,
        );
        arena.write_input(slot, &record);
    }
    arena.write_state(slot, state);
    arena.write_tick(
        slot,
        TICK,
        TickRecord {
            block: [0, 64, 0],
            fraction: [0; 3],
            body_yaw: 0,
            head_yaw: 0,
            pitch: 0,
            walk_position: 0,
            walk_speed: tick.case.walk_speed.to_bits(),
        },
        Freshness::Fresh,
    );
    arena.write_cull(
        slot,
        CullRecord {
            block: [0, 64, 0],
            radius: f16_up(2.0),
            flags: CULL_VALID | EntityViews::WORLD.cull_flags(),
        },
    );
    let upload = arena.take_upload();
    let mut encoder = gpu
        .device
        .create_command_encoder(&CommandEncoderDescriptor::default());
    entity_gpu.upload(&gpu.device, &gpu.queue, &mut encoder, upload.records());
    let frame = FrameUniform {
        frustum: [[0.0, 0.0, 0.0, 1.0]; 5],
        tick: TICK,
        partial_tick: 0.0,
        viewport: [854.0, 480.0],
        view: EntityViews::WORLD.frame_bit(),
        ..FrameUniform::default()
    };
    entity_gpu.write_frame(&gpu.queue, &frame, upload.slot_count);
    entity_gpu.encode_compute(&mut encoder, None, None);
    gpu.queue.submit([encoder.finish()]);

    let pose_case = PoseCase {
        model: tick.case.name.to_owned(),
        layer: "main".to_owned(),
        inputs: tick.inputs,
    };
    let mut slots = HashMap::new();
    slots.insert(
        slot,
        Slot {
            case: &pose_case,
            entity: tick.entity,
            layers: tick.layers,
        },
    );
    let (seen, _, _) = compare_with_cpu(gpu, entity_gpu, library, capacities, &slots);
    assert_eq!(seen, 1, "{} tick {}", tick.case.name, tick.age_tick);
}
