use glam::Vec3;
use mcrs_minecraft_entity_animation::{
    ClipLibrary, ControllerLibrary, EntityAnimation, EntityQuery, Pose, PoseBinding, PoseBone,
    PropertyDeclarations, QuerySource, Rig,
};
use mcrs_minecraft_entity_geometry::GeometryFile;
use mcrs_minecraft_entity_model::BakedGeometry;
use mcrs_minecraft_pack_file::{ClientEntityFile, PackDiagnostic};
use mcrs_molang::Value;
use mcrs_molang_vm::ScalarVm;

const GEOMETRY: &str = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
    "description": {"identifier": "geometry.test", "texture_width": 16, "texture_height": 16},
    "bones": [{"name": "bone", "pivot": [0, 0, 0], "rotation": [20, 0, 0]}]}]}"#;

struct Inputs {
    life_time: f32,
    baby: bool,
}

impl QuerySource for Inputs {
    fn query(&self, query: EntityQuery) -> Option<Value> {
        match query {
            EntityQuery::LifeTime => Some(Value::Number(self.life_time)),
            EntityQuery::IsBaby => Some(Value::Number(if self.baby { 1.0 } else { 0.0 })),
            _ => None,
        }
    }
}

pub(crate) struct Fixture {
    pub rig: Rig,
    pub diagnostics: Vec<PackDiagnostic>,
    geometry: BakedGeometry,
    pub entity: EntityAnimation,
    vm: ScalarVm,
}

impl Fixture {
    fn new(scripts: &str, animations: &str) -> Self {
        let fixture = Self::with_controllers(scripts, animations, "{}");
        assert!(fixture.diagnostics.is_empty(), "{:#?}", fixture.diagnostics);
        fixture
    }

    pub(crate) fn with_controllers(scripts: &str, animations: &str, controllers: &str) -> Self {
        let names: Vec<String> = ["a", "b", "c", "main", "inner"]
            .iter()
            .map(|name| format!(r#""{name}": "animation.test.{name}""#))
            .collect();
        let names = format!("{{{}}}", names.join(","));
        Self::with_animations(scripts, &names, animations, controllers)
    }

    pub(crate) fn with_animations(
        scripts: &str,
        names: &str,
        animations: &str,
        controllers: &str,
    ) -> Self {
        let mut library = ClipLibrary::new();
        library
            .add_file(&format!(
                r#"{{"format_version": "1.8.0", "animations": {animations}}}"#
            ))
            .unwrap();
        let mut controller_library = ControllerLibrary::new();
        controller_library
            .add_file(&format!(
                r#"{{"format_version": "1.10.0", "animation_controllers": {controllers}}}"#
            ))
            .unwrap();
        let definition = ClientEntityFile::parse(&format!(
            r#"{{"format_version": "1.10.0", "minecraft:client_entity": {{"description": {{
                "identifier": "test", "animations": {names}, "scripts": {scripts}}}}}}}"#
        ))
        .unwrap();
        let mut diagnostics = Vec::new();
        let rig = Rig::compile(
            &definition,
            &library,
            &controller_library,
            &PropertyDeclarations::default(),
            &mut diagnostics,
        );
        let file: GeometryFile = GEOMETRY.parse().unwrap();
        let geometry = file.geometries[0].bake(&mut Vec::new()).unwrap();
        let entity = EntityAnimation::new(&rig, 0);
        Self {
            rig,
            diagnostics,
            geometry,
            entity,
            vm: ScalarVm::new(),
        }
    }

    pub(crate) fn frame(&mut self, clock: f32, baby: bool) -> [Vec3; 3] {
        let inputs = Inputs {
            life_time: clock / 20.0,
            baby,
        };
        self.entity.update(&self.rig, &mut self.vm, clock, &inputs);
        let binding = PoseBinding::new(&self.rig, &self.geometry);
        let mut pose = Pose::new(&self.rig);
        self.entity
            .pose(&self.rig, &mut self.vm, &binding, &mut pose);
        let bone = self
            .rig
            .bone("bone")
            .map_or(PoseBone::REST, |index| pose.bones[index]);
        [
            Vec3::new(20.0, 0.0, 0.0) + bone.rotation,
            bone.position,
            bone.scale,
        ]
    }

    pub(crate) fn variable(&self, name: &str) -> Option<f32> {
        let slot = self.rig.layout().slot(name)?;
        self.entity.variable_number(slot)
    }
}

fn close(actual: Vec3, expected: Vec3) {
    assert!(
        actual.abs_diff_eq(expected, 1e-4),
        "{actual} is not {expected}"
    );
}

#[test]
fn weights_add_rotations_multiply_scales_and_this_reads_the_pose_before_the_clip() {
    let mut fixture = Fixture::new(
        r#"{"animate": [{"a": 0.5}, "b"]}"#,
        r#"{
            "animation.test.a": {"loop": true, "bones": {"Bone": {"rotation": [10, 0, 0], "scale": 2}}},
            "animation.test.b": {"loop": true, "bones": {"bone": {"rotation": ["this * 2", 0, 0], "scale": [3]}}}
        }"#,
    );
    let [rotation, _, scale] = fixture.frame(0.0, false);
    close(rotation, Vec3::new(75.0, 0.0, 0.0));
    close(scale, Vec3::splat((1.0 + (2.0 - 1.0) * 0.5) * 3.0));
}

#[test]
fn an_override_resets_rotation_and_position_but_keeps_a_scale_it_does_not_animate() {
    let mut fixture = Fixture::new(
        r#"{"animate": ["a", "b"]}"#,
        r#"{
            "animation.test.a": {"loop": true, "bones": {"bone": {"rotation": [10, 0, 0], "position": [5, 5, 5], "scale": 2}}},
            "animation.test.b": {"loop": true, "override_previous_animation": true, "bones": {"bone": {"position": [1, 2, 3]}}}
        }"#,
    );
    let [rotation, position, scale] = fixture.frame(0.0, false);
    close(rotation, Vec3::new(20.0, 0.0, 0.0));
    close(position, Vec3::new(1.0, 2.0, 3.0));
    close(scale, Vec3::splat(2.0));
}

#[test]
fn catmull_rom_takes_its_missing_neighbour_from_the_end_keyframe_or_across_the_seam() {
    let halfway = 0.5 * (10.0 * 0.5 + 40.0 * 0.25 - 30.0 * 0.125);
    let back = 0.5 * (20.0 - 50.0 * 0.25 + 30.0 * 0.125);
    for (mode, at_first, at_second) in [
        (r#""hold_on_last_frame""#, halfway, back),
        ("true", 5.0, 5.0),
    ] {
        let mut fixture = Fixture::new(
            r#"{"animate": ["a"]}"#,
            &format!(
                r#"{{"animation.test.a": {{"loop": {mode}, "bones": {{"bone": {{"position": {{
                    "0": {{"post": [0, 0, 0], "lerp_mode": "catmullrom"}},
                    "1": {{"post": [10, 0, 0], "lerp_mode": "catmullrom"}},
                    "2": {{"post": [0, 0, 0], "lerp_mode": "catmullrom"}}}}}}}}}}}}"#
            ),
        );
        fixture.frame(0.0, false);
        let [_, first, _] = fixture.frame(10.0, false);
        close(first, Vec3::new(at_first, 0.0, 0.0));
        let [_, second, _] = fixture.frame(30.0, false);
        close(second, Vec3::new(at_second, 0.0, 0.0));
    }
}

#[test]
fn the_loop_modes_wrap_hold_or_finish_the_time() {
    let clip = |name: &str, mode: &str| {
        format!(
            r#""animation.test.{name}": {{"loop": {mode}, "bones": {{"bone": {{"position": {{"0": [0, 0, 0], "1": [10, 0, 0]}}}}}}}}"#
        )
    };
    for (mode, expected) in [
        ("true", Some(5.0)),
        (r#""hold_on_last_frame""#, Some(10.0)),
        ("false", None),
    ] {
        let mut fixture =
            Fixture::new(r#"{"animate": ["a"]}"#, &format!("{{{}}}", clip("a", mode)));
        fixture.frame(100.0, false);
        let [_, position, _] = fixture.frame(130.0, false);
        let expected = expected.map_or(Vec3::ZERO, |x| Vec3::new(x, 0.0, 0.0));
        close(position, expected);
    }
}

#[test]
fn a_start_delay_holds_the_time_and_a_weight_of_zero_restarts_the_clip() {
    let mut fixture = Fixture::new(
        r#"{"animate": [{"a": "q.is_baby"}]}"#,
        r#"{"animation.test.a": {"loop": true, "start_delay": 0.5, "animation_length": 10,
            "bones": {"bone": {"position": {"0": [0, 0, 0], "10": [100, 0, 0]}}}}}"#,
    );
    assert_eq!(
        fixture.frame(0.0, true)[1],
        Vec3::ZERO,
        "the delay adds nothing"
    );
    close(fixture.frame(10.0, true)[1], Vec3::ZERO);
    close(fixture.frame(30.0, true)[1], Vec3::new(10.0, 0.0, 0.0));
    fixture.frame(40.0, false);
    fixture.frame(50.0, true);
    close(fixture.frame(70.0, true)[1], Vec3::ZERO);
    close(fixture.frame(80.0, true)[1], Vec3::new(5.0, 0.0, 0.0));
}

#[test]
fn a_weight_follows_a_variable_that_a_channel_writes() {
    let mut fixture = Fixture::new(
        r#"{"animate": ["a", {"b": "v.n < 2"}]}"#,
        r#"{
            "animation.test.a": {"loop": true, "bones": {"bone": {"position": ["v.n = v.n + 1; return 0;", 0, 0]}}},
            "animation.test.b": {"loop": true, "bones": {"bone": {"position": [0, 4, 0]}}}
        }"#,
    );
    let shown = Vec3::new(0.0, 4.0, 0.0);
    close(fixture.frame(0.0, false)[1], shown);
    close(fixture.frame(0.0, false)[1], shown);
    close(fixture.frame(0.0, false)[1], Vec3::ZERO);
}

#[test]
fn a_weight_follows_a_variable_that_an_earlier_clip_writes_in_the_same_frame() {
    for (field, expected) in [
        (
            r#""blend_weight": "v.x = q.life_time > 0.4; return 1;""#,
            [0.0, 1.0],
        ),
        (
            r#""anim_time_update": "v.x = q.life_time > 0.4; return 0;""#,
            [0.0, 1.0],
        ),
        (
            r#""animation_length": 0.5, "loop_delay": "v.x = 1; return 0;""#,
            [0.0, 1.0],
        ),
        (r#""start_delay": "v.x = 1; return 0;""#, [1.0, 0.0]),
    ] {
        let mut fixture = Fixture::new(
            r#"{"pre_animation": ["v.x = 0;"], "animate": ["a", {"b": "v.x"}]}"#,
            &format!(
                r#"{{
                    "animation.test.a": {{"loop": true, {field}, "bones": {{}}}},
                    "animation.test.b": {{"loop": true, "bones": {{"bone": {{"position": [1, 0, 0]}}}}}}
                }}"#
            ),
        );
        let shown = [0.0, 20.0].map(|clock| fixture.frame(clock, false)[1].x);
        assert_eq!(shown, expected, "{field}");
    }
}

#[test]
fn a_blend_weight_of_zero_hides_the_clip_but_keeps_its_time_running() {
    let mut fixture = Fixture::new(
        r#"{"animate": ["a"]}"#,
        r#"{"animation.test.a": {"loop": true, "animation_length": 10, "blend_weight": "q.is_baby",
            "bones": {"bone": {"position": {"0": [0, 0, 0], "10": [100, 0, 0]}}}}}"#,
    );
    fixture.frame(0.0, true);
    close(fixture.frame(20.0, false)[1], Vec3::ZERO);
    close(fixture.frame(40.0, true)[1], Vec3::new(20.0, 0.0, 0.0));
}

#[test]
fn the_time_is_zero_in_the_frame_that_ends_a_loop_delay() {
    let mut fixture = Fixture::new(
        r#"{"animate": ["a"]}"#,
        r#"{"animation.test.a": {"loop": true, "animation_length": 10, "loop_delay": 0.5,
            "anim_time_update": "q.is_baby ? 12 : 3",
            "bones": {"bone": {"position": {"0": [0, 0, 0], "10": [100, 0, 0]}}}}}"#,
    );
    close(fixture.frame(0.0, false)[1], Vec3::new(30.0, 0.0, 0.0));
    close(fixture.frame(20.0, true)[1], Vec3::ZERO);
    close(fixture.frame(40.0, false)[1], Vec3::ZERO);
    close(fixture.frame(60.0, false)[1], Vec3::new(30.0, 0.0, 0.0));
}

#[test]
fn each_geometry_adds_the_shared_change_to_its_own_rest_rotation() {
    let mut fixture = Fixture::new(
        r#"{"animate": ["a"]}"#,
        r#"{"animation.test.a": {"loop": true, "bones": {"bone": {"rotation": [10, 0, 0]}}}}"#,
    );
    fixture.frame(0.0, false);
    let saddle: GeometryFile = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
        "description": {"identifier": "geometry.saddle", "texture_width": 16, "texture_height": 16},
        "bones": [{"name": "bone", "pivot": [0, 0, 0], "rotation": [5, 0, 0]}]}]}"#
        .parse()
        .unwrap();
    let saddle = saddle.geometries[0].bake(&mut Vec::new()).unwrap();
    let binding = PoseBinding::new(&fixture.rig, &fixture.geometry);
    let mut pose = Pose::new(&fixture.rig);
    fixture
        .entity
        .pose(&fixture.rig, &mut fixture.vm, &binding, &mut pose);
    let saddle_binding = PoseBinding::new(&fixture.rig, &saddle);
    let body = binding.model_transforms(&fixture.geometry, &pose)[0];
    let saddle = saddle_binding.model_transforms(&saddle, &pose)[0];
    let angle = |transform: glam::Affine3A| {
        let up = transform.matrix3 * glam::Vec3A::Y;
        up.z.atan2(up.y).to_degrees().abs()
    };
    assert!(
        (angle(body) - 30.0).abs() < 1e-3 && (angle(saddle) - 15.0).abs() < 1e-3,
        "the body turns 20 + 10 and the saddle 5 + 10 degrees: {} / {}",
        angle(body),
        angle(saddle)
    );
}

#[test]
fn script_arrays_are_one_program_and_a_script_runs_again_when_its_inputs_change() {
    let mut fixture = Fixture::new(
        r#"{
            "initialize": ["v.count = 10;"],
            "pre_animation": ["q.is_baby ? {", "v.doubled = q.life_time * 2;", "};", "v.count = v.count + 1;"],
            "animate": []
        }"#,
        "{}",
    );
    fixture.frame(0.0, true);
    fixture.frame(20.0, true);
    assert_eq!(fixture.variable("doubled"), Some(2.0));
    assert_eq!(
        fixture.variable("count"),
        Some(12.0),
        "a script that reads its own write runs each frame"
    );
    let mut fixture = Fixture::new(
        r#"{"pre_animation": ["v.doubled = q.life_time * 2;"], "animate": []}"#,
        "{}",
    );
    fixture.frame(20.0, false);
    fixture.frame(20.0, false);
    fixture.frame(40.0, false);
    assert_eq!(fixture.variable("doubled"), Some(4.0));
}

#[test]
fn a_bone_relative_to_the_entity_keeps_its_rotation_and_follows_its_parent_pivot() {
    let geometry = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
        "description": {"identifier": "geometry.test", "texture_width": 16, "texture_height": 16},
        "bones": [{"name": "parent", "pivot": [0, 0, 0]},
                  {"name": "child", "parent": "parent", "pivot": [0, 4, 2]}]}]}"#;
    let mut fixture = Fixture::new(
        r#"{"animate": ["a"]}"#,
        r#"{"animation.test.a": {"loop": true, "bones": {
            "parent": {"rotation": [0, 90, 0]},
            "child": {"rotation": [0, 0, 0], "relative_to": {"rotation": "entity"}}}}}"#,
    );
    let file: GeometryFile = geometry.parse().unwrap();
    fixture.geometry = file.geometries[0].bake(&mut Vec::new()).unwrap();
    fixture.frame(0.0, false);
    let binding = PoseBinding::new(&fixture.rig, &fixture.geometry);
    let mut pose = Pose::new(&fixture.rig);
    fixture
        .entity
        .pose(&fixture.rig, &mut fixture.vm, &binding, &mut pose);
    let transforms = binding.model_transforms(&fixture.geometry, &pose);
    let pivot = fixture.geometry.bones[1].pivot;
    assert!(
        transforms[1]
            .matrix3
            .abs_diff_eq(glam::Mat3A::IDENTITY, 1e-6),
        "the parent rotation does not turn the child: {:?}",
        transforms[1].matrix3
    );
    close(
        transforms[1].transform_point3(pivot),
        transforms[0].transform_point3(pivot),
    );
    assert!(
        !transforms[0]
            .transform_point3(pivot)
            .abs_diff_eq(pivot, 1e-3),
        "the parent moves the pivot of the child"
    );
}
