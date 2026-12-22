use std::collections::{BTreeMap, HashMap};

use mcrs_minecraft_entity_animation::{EntityAnimation, Pose, PoseBinding, PropertyDeclarations};
use mcrs_minecraft_entity_library::{EntityLibrary, EntityPack};
use mcrs_minecraft_entity_view::SlotArena;
use mcrs_molang_vm::ScalarVm;

use super::pose_parity::{
    CaseQueries, CaseSpec, DrawnLayer, Inputs, PoseCase, Slot, compare_with_cpu, pose_pass,
    write_case,
};
use crate::support;

const CROSS_FADE_ENTITY: &str = r#"{"minecraft:client_entity":{"description":{"identifier":"test:fades",
    "geometry":{"default":"geometry.fades"},"textures":{"default":"t"},
    "animations":{"base":"animation.fades.base","after":"animation.fades.after",
        "plain":"animation.fades.plain","reads":"animation.fades.reads",
        "east":"animation.fades.east","west":"animation.fades.west",
        "low":"animation.fades.low","high":"animation.fades.high","rest":"animation.fades.rest",
        "this":"controller.animation.fades.this","short":"controller.animation.fades.short",
        "outer":"controller.animation.fades.outer","inner":"controller.animation.fades.inner",
        "still":"animation.fades.still","moved":"animation.fades.moved",
        "lean":"animation.fades.lean","held":"animation.fades.held",
        "sum":"controller.animation.fades.sum","entity":"controller.animation.fades.entity"},
    "scripts":{"animate":["base","this","short","outer","sum","entity","after"]},
    "render_controllers":["controller.render.t"]}}}"#;

const CROSS_FADE_GEOMETRY: &str = r#"{"format_version":"1.12.0","minecraft:geometry":[{
    "description":{"identifier":"geometry.fades","texture_width":16,"texture_height":16},
    "bones":[
        {"name":"reads","pivot":[0,4,0],"rotation":[10,0,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},
        {"name":"short","pivot":[0,4,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},
        {"name":"nest","pivot":[0,4,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},
        {"name":"sum","pivot":[0,4,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},
        {"name":"turn","pivot":[0,4,0],"cubes":[{"origin":[-1,0,-1],"size":[2,2,2],"uv":[0,0]}]},
        {"name":"head","parent":"turn","pivot":[0,8,0],"cubes":[{"origin":[-1,8,-1],"size":[2,2,2],"uv":[0,0]}]}
    ]}]}"#;

const CROSS_FADE_ANIMATIONS: &str = r#"{"format_version":"1.8.0","animations":{
    "animation.fades.still":{"loop":true,"bones":{"sum":{"rotation":[0,10,0],"position":[1,0,0]}}},
    "animation.fades.moved":{"loop":true,"bones":{"sum":{"rotation":[0,70,0],"position":[0,3,0]}}},
    "animation.fades.lean":{"loop":true,"bones":{"head":{"rotation":[15,0,0]}}},
    "animation.fades.held":{"loop":true,"bones":{"head":{"relative_to":{"rotation":"entity"},
        "rotation":[0,30,0]}}},
    "animation.fades.base":{"loop":true,"bones":{"turn":{"rotation":[40,0,0]},
        "reads":{"rotation":[20,0,0],"position":[1,0,0]},
        "short":{"rotation":[0,5,0]},"nest":{"rotation":[0,5,0]}}},
    "animation.fades.plain":{"loop":true,"bones":{"reads":{"rotation":[40,0,0],"scale":2}}},
    "animation.fades.reads":{"loop":true,"bones":{"reads":{
        "rotation":["this * 0.5 + 30",0,0],"position":["(v.unset ?? 5) + this",0,0],"scale":3}}},
    "animation.fades.east":{"loop":true,"bones":{"short":{"rotation":[0,170,0]}}},
    "animation.fades.west":{"loop":true,"bones":{"short":{"rotation":[0,-170,0]}}},
    "animation.fades.low":{"loop":true,"bones":{"nest":{"rotation":[0,-135,0]}}},
    "animation.fades.high":{"loop":true,"bones":{"nest":{"rotation":[0,135,0]}}},
    "animation.fades.rest":{"loop":true,"bones":{"nest":{"rotation":[0,20,0]}}},
    "animation.fades.after":{"loop":true,"bones":{"reads":{
        "rotation":[0,"(v.unset ?? 1) + this",0]}}}}}"#;

const CROSS_FADE_CONTROLLERS: &str = r#"{"format_version":"1.10.0","animation_controllers":{
    "controller.animation.fades.sum":{"states":{
        "default":{"animations":["still"],"transitions":[{"other":"q.life_time > 0"}],"blend_transition":1},
        "other":{"animations":["moved"]}}},
    "controller.animation.fades.entity":{"states":{
        "default":{"animations":["lean"],"transitions":[{"other":"q.life_time > 0"}],"blend_transition":1},
        "other":{"animations":["held"]}}},
    "controller.animation.fades.this":{"states":{
        "default":{"animations":["plain"],"transitions":[{"other":"q.life_time > 0"}],"blend_transition":1},
        "other":{"animations":["reads"]}}},
    "controller.animation.fades.short":{"states":{
        "default":{"animations":["east"],"transitions":[{"other":"q.life_time > 0"}],"blend_transition":1,
            "blend_via_shortest_path":true},
        "other":{"animations":["west"]}}},
    "controller.animation.fades.outer":{"states":{
        "default":{"animations":["inner"],"transitions":[{"other":"q.life_time > 0"}],"blend_transition":1},
        "other":{"animations":["rest"]}}},
    "controller.animation.fades.inner":{"states":{
        "default":{"animations":["low"],"transitions":[{"other":"q.life_time > 0"}],"blend_transition":1,
            "blend_via_shortest_path":true},
        "other":{"animations":["high"]}}}}}"#;

const CROSS_FADE_RENDER_CONTROLLER: &str = r#"{"render_controllers":{"controller.render.t":{"geometry":"Geometry.default","textures":["Texture.default"]}}}"#;

#[test]
fn the_gpu_pose_agrees_with_the_cpu_at_the_start_and_in_the_middle_of_each_controller_cross_fade() {
    let Some(gpu) = support::Gpu::new() else {
        panic!("no adapter: the GPU pose parity needs a GPU");
    };
    let pack = EntityPack::load(
        [
            ("entity/fades.entity.json", CROSS_FADE_ENTITY),
            ("geometry/fades.json", CROSS_FADE_GEOMETRY),
            ("animations/fades.animation.json", CROSS_FADE_ANIMATIONS),
            ("animation_controllers/fades.json", CROSS_FADE_CONTROLLERS),
            (
                "render_controllers/fades.json",
                CROSS_FADE_RENDER_CONTROLLER,
            ),
        ],
        &PropertyDeclarations::default(),
    );
    assert!(pack.diagnostics.is_empty(), "{:?}", pack.diagnostics);
    let library = EntityLibrary::build(&pack.sources(), &[support::white_texture()], 2048);
    let tables = &library.definitions[0];
    assert!(tables.program.is_ok(), "{:?}", tables.program);
    let entity = &pack.entities[0];
    let baked = entity.geometries[0].as_ref().unwrap();
    let mut vm = ScalarVm::new();
    let mut animation = EntityAnimation::new(&entity.rig, 0);
    let case = |age_ticks: f64| PoseCase {
        model: "test:fades".to_owned(),
        layer: "main".to_owned(),
        inputs: Inputs {
            walk_position: 0.0,
            walk_speed: 0.0,
            head_yaw_degrees: 0.0,
            head_pitch_degrees: 0.0,
            age_ticks,
            swimming: false,
            clip_start_ticks: BTreeMap::new(),
            player: None,
        },
    };
    let [sum, relative] = [4, 5].map(|controller| entity.rig.fade_is_weighted_sum(controller));
    assert!(sum && !relative);
    let [start, change, middle] = [case(0.0), case(10.0), case(20.0)];
    let inputs = &start.inputs;
    animation.update(&entity.rig, &mut vm, 0.0, &CaseQueries { inputs });
    let binding = PoseBinding::new(&entity.rig, baked);
    let mut pose = Pose::new(&entity.rig);
    for case in [&change, &middle] {
        let inputs = &case.inputs;
        let age = inputs.age_ticks as f32;
        animation.update(&entity.rig, &mut vm, age, &CaseQueries { inputs });
        animation
            .clone()
            .pose(&entity.rig, &mut vm, &binding, &mut pose);
        let reference = binding.model_transforms(baked, &pose);
        let mut arena = SlotArena::new();
        arena.set_input_values(library.input_values());
        let slot = write_case(
            &mut arena,
            &CaseSpec {
                tables,
                definition: 0,
                geometry: 0,
                entity,
                inputs,
            },
            &mut animation.clone(),
            &mut vm,
            &mut pose,
        );
        let slots = HashMap::from([(
            slot,
            Slot {
                case,
                entity,
                layers: vec![DrawnLayer {
                    geometry: 0,
                    reference,
                }],
            },
        )]);
        let (entity_gpu, capacities) = pose_pass(&gpu, &library, &mut arena);
        let (seen, _, _) = compare_with_cpu(&gpu, &entity_gpu, &library, capacities, &slots);
        assert_eq!(seen, 1, "{age}");
    }
}
