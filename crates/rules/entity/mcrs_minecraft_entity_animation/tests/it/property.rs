use glam::Vec3;
use mcrs_minecraft_entity_animation::{
    ClipLibrary, ControllerLibrary, EntityAnimation, EntityProperties, EntityQuery, Pose,
    PoseBinding, PoseBone, PropertyDeclarations, PropertyError, PropertyKind, QuerySource, Rig,
};
use mcrs_minecraft_entity_geometry::GeometryFile;
use mcrs_minecraft_pack_file::{ClientEntityFile, DiagnosticKind};
use mcrs_molang::{Literal, Value};
use mcrs_molang_vm::ScalarVm;

const GEOMETRY: &str = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
    "description": {"identifier": "geometry.turret", "texture_width": 16, "texture_height": 16},
    "bones": [{"name": "turret", "pivot": [0, 0, 0]}]}]}"#;
const DEFINITION: &str = r#"{"format_version": "1.10.0", "minecraft:client_entity": {"description": {
    "identifier": "game:turret", "animations": {"aim": "animation.turret.aim"},
    "scripts": {"animate": ["aim"]}}}}"#;
const ANIMATIONS: &str = r#"{"format_version": "1.8.0", "animations": {"animation.turret.aim": {
    "loop": true, "bones": {"turret": {"rotation": [
        "query.property('game:recoil')",
        "-query.property('game:turret_yaw')",
        "query.property('game:undeclared')"], "position": [
        "query.has_property('game:recoil')",
        "query.has_property('game:undeclared')",
        "query.has_property('game:turret_yaw') ? query.property('game:turret_yaw') : 5"]}}}}}"#;

struct Frame<'a> {
    properties: &'a EntityProperties,
    age: u32,
    partial_tick: f32,
}

impl QuerySource for Frame<'_> {
    fn query(&self, query: EntityQuery) -> Option<Value> {
        match query {
            EntityQuery::Property(id) => Some(self.properties.at_frame(
                id,
                Some(self.age),
                self.partial_tick,
            )),
            EntityQuery::HasProperty(id) => Some(Value::Number(
                if id.is_some_and(|id| self.properties.has(id)) {
                    1.0
                } else {
                    0.0
                },
            )),
            _ => None,
        }
    }
}

#[test]
fn a_channel_reads_each_property_at_its_declared_rate() -> Result<(), PropertyError> {
    let mut declarations = PropertyDeclarations::default();
    let yaw = declarations.declare("game:turret_yaw", PropertyKind::InterpolatedNumber)?;
    let recoil = declarations.declare("game:recoil", PropertyKind::SteppedNumber)?;
    let mut library = ClipLibrary::new();
    library.add_file(ANIMATIONS).unwrap();
    let definition = ClientEntityFile::parse(DEFINITION).unwrap();
    let mut diagnostics = Vec::new();
    let rig = Rig::compile(
        &definition,
        &library,
        &ControllerLibrary::new(),
        &declarations,
        &mut diagnostics,
    );
    let kinds: Vec<DiagnosticKind> = diagnostics.iter().map(|found| found.kind).collect();
    assert_eq!(kinds, [DiagnosticKind::LoadWarning], "{diagnostics:#?}");
    let file: GeometryFile = GEOMETRY.parse().unwrap();
    let geometry = file.geometries[0].bake(&mut Vec::new()).unwrap();
    let binding = PoseBinding::new(&rig, &geometry);

    let absent = EntityProperties::default();
    let mut set = EntityProperties::default();
    for (age, yaw_value, recoil_value) in [(4, 10.0, 1.0), (5, 30.0, 3.0)] {
        set.set_at_age(&declarations, yaw, Literal::Number(yaw_value), age)?;
        set.set_at_age(&declarations, recoil, Literal::Number(recoil_value), age)?;
    }
    let mut snapped = set.clone();
    snapped.snap(&declarations, yaw, Literal::Number(90.0))?;
    let mut pending = set.clone();
    pending.set_at_age(&declarations, yaw, Literal::Number(50.0), 6)?;

    let cases = [
        ("no value", &absent, 5, Vec3::ZERO, Vec3::new(0.0, 0.0, 5.0)),
        (
            "the tick of the value",
            &set,
            5,
            Vec3::new(3.0, -15.0, 0.0),
            Vec3::new(1.0, 0.0, 15.0),
        ),
        (
            "a tick without a new value",
            &set,
            6,
            Vec3::new(3.0, -30.0, 0.0),
            Vec3::new(1.0, 0.0, 30.0),
        ),
        (
            "the running values before the tick of a new value",
            &pending,
            5,
            Vec3::new(3.0, -15.0, 0.0),
            Vec3::new(1.0, 0.0, 15.0),
        ),
        (
            "the tick of a value that was set before it",
            &pending,
            6,
            Vec3::new(3.0, -35.0, 0.0),
            Vec3::new(1.0, 0.0, 35.0),
        ),
        (
            "a tick after a value that was set before its tick",
            &pending,
            7,
            Vec3::new(3.0, -50.0, 0.0),
            Vec3::new(1.0, 0.0, 50.0),
        ),
        (
            "a snapped value",
            &snapped,
            5,
            Vec3::new(3.0, -90.0, 0.0),
            Vec3::new(1.0, 0.0, 90.0),
        ),
    ];
    for (name, properties, age, rotation, position) in cases {
        let mut vm = ScalarVm::new();
        let mut entity = EntityAnimation::new(&rig, 0);
        let mut pose = Pose::new(&rig);
        let frame = Frame {
            properties,
            age,
            partial_tick: 0.25,
        };
        entity.update(&rig, &mut vm, age as f32 + frame.partial_tick, &frame);
        entity.pose(&rig, &mut vm, &binding, &mut pose);
        let expected = PoseBone {
            rotation,
            position,
            ..PoseBone::REST
        };
        assert_eq!(pose.bones, [expected], "{name}");
    }
    Ok(())
}

#[test]
fn a_rejected_value_leaves_the_properties_unchanged() -> Result<(), PropertyError> {
    let mut declarations = PropertyDeclarations::default();
    let yaw = declarations.declare("game:turret_yaw", PropertyKind::InterpolatedNumber)?;
    let recoil = declarations.declare("game:recoil", PropertyKind::SteppedNumber)?;
    let mode = declarations.declare("game:mode", PropertyKind::Text(vec!["idle".into()]))?;
    let mut set = EntityProperties::default();
    set.set_at_age(&declarations, yaw, Literal::Number(30.0), 5)?;
    set.set_at_age(&declarations, recoil, Literal::Number(3.0), 5)?;
    for (id, value, error) in [
        (yaw, Literal::Number(f32::NAN), PropertyError::NotFinite),
        (
            recoil,
            Literal::Number(f32::INFINITY),
            PropertyError::NotFinite,
        ),
        (mode, Literal::String("busy"), PropertyError::UnknownText),
    ] {
        let before = set.clone();
        assert_eq!(set.set_at_age(&declarations, id, value, 6), Err(error));
        assert_eq!(set.snap(&declarations, id, value), Err(error));
        assert_eq!(set, before);
    }
    Ok(())
}
