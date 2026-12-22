use glam::{Affine3A, Vec3};
use mcrs_minecraft_entity_animation::{
    EntityAnimation, EntityQuery, Pose, PoseBinding, PropertyDeclarations, QuerySource, Rig,
};
use mcrs_minecraft_entity_geometry::GeometryFile;
use mcrs_minecraft_entity_model::BakedGeometry;
use mcrs_minecraft_pack_file::ClientEntityFile;
use mcrs_molang::Value;
use mcrs_molang_vm::ScalarVm;

use crate::pack;

const GEOMETRY: &str = r#"{"format_version": "1.16.0", "minecraft:geometry": [{
    "description": {"identifier": "geometry.test", "texture_width": 16, "texture_height": 16},
    "bones": [
        {"name": "root", "pivot": [0, 0, 0]},
        {"name": "arm", "parent": "root", "pivot": [0, 0, 0],
         "locators": {"Hand": {"offset": [1, 2, 3], "ignore_inherited_scale": true}}}
    ]}]}"#;

struct Walking;

impl QuerySource for Walking {
    fn query(&self, query: EntityQuery) -> Option<Value> {
        match query {
            EntityQuery::ModifiedDistanceMoved => Some(Value::Number(17.3)),
            EntityQuery::ModifiedMoveSpeed => Some(Value::Number(0.4)),
            EntityQuery::LifeTime => Some(Value::Number(2.0)),
            _ => None,
        }
    }
}

fn posed(rig: &Rig, geometry: &BakedGeometry) -> (PoseBinding, Pose) {
    let mut vm = ScalarVm::new();
    let mut entity = EntityAnimation::new(rig, 0);
    entity.update(rig, &mut vm, 40.0, &Walking);
    let binding = PoseBinding::new(rig, geometry);
    let mut pose = Pose::new(rig);
    entity.pose(rig, &mut vm, &binding, &mut pose);
    (binding, pose)
}

fn scaled_root(scale: &str) -> Rig {
    let definition = ClientEntityFile::parse(
        r#"{"format_version": "1.10.0", "minecraft:client_entity": {"description": {
            "identifier": "test", "animations": {"a": "animation.test.a"},
            "scripts": {"animate": ["a"]}}}}"#,
    )
    .unwrap();
    let mut library = mcrs_minecraft_entity_animation::ClipLibrary::new();
    library
        .add_file(&format!(
            r#"{{"format_version": "1.8.0", "animations": {{"animation.test.a":
                {{"loop": true, "bones": {{"root": {{"scale": {scale}}}}}}}}}}}"#
        ))
        .unwrap();
    let mut diagnostics = Vec::new();
    let rig = Rig::compile(
        &definition,
        &library,
        &mcrs_minecraft_entity_animation::ControllerLibrary::new(),
        &PropertyDeclarations::default(),
        &mut diagnostics,
    );
    assert!(diagnostics.is_empty(), "{diagnostics:#?}");
    rig
}

#[test]
fn one_posed_bone_or_locator_agrees_with_the_whole_model() {
    let file: GeometryFile = GEOMETRY.parse().unwrap();
    let inline = file.geometries[0].bake(&mut Vec::new()).unwrap();
    let frog = pack::geometries("frog").remove(0);
    for (rig, geometry) in [
        (pack::rig("frog"), &frog),
        (scaled_root("[2, 3, 4]"), &inline),
    ] {
        let (binding, pose) = posed(&rig, geometry);
        let single: Vec<Option<Affine3A>> = (0..geometry.bones.len())
            .map(|bone| binding.bone_transform(geometry, &pose, bone))
            .collect();
        let whole: Vec<Option<Affine3A>> = binding
            .model_transforms(geometry, &pose)
            .into_iter()
            .map(Some)
            .collect();
        assert_eq!(single, whole, "{}", geometry.identifier);
    }

    let hand = inline.locator_index("hand").unwrap();
    for (scale, expected) in [
        (
            "[2, 3, 4]",
            Some(Affine3A::from_translation(Vec3::new(-2.0, 6.0, 12.0))),
        ),
        ("[0, 3, 4]", None),
    ] {
        let (binding, pose) = posed(&scaled_root(scale), &inline);
        assert_eq!(
            binding.locator_transform(&inline, &pose, hand),
            expected,
            "{scale}"
        );
    }
}
