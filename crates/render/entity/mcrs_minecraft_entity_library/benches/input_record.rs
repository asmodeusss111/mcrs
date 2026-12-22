use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use mcrs_minecraft_entity_animation::{
    EntityAnimation, EntityQuery, Pose, PropertyDeclarations, QuerySource,
};
use mcrs_minecraft_entity_library::{
    EntityLibrary, EntityPack, InputFrame, StateRecord, input_record,
};
use mcrs_molang::Value;
use mcrs_molang_vm::ScalarVm;

const MOBS: usize = 1_000;
const BONES: usize = 12;

#[derive(Clone, Copy, PartialEq)]
enum WeightInputs {
    Held,
    Changing,
}

struct Frame {
    clock: f32,
    weight_inputs: WeightInputs,
}

impl QuerySource for Frame {
    fn query(&self, query: EntityQuery) -> Option<Value> {
        let changing = self.weight_inputs == WeightInputs::Changing;
        match query {
            EntityQuery::LifeTime => Some(Value::Number(self.clock / 20.0)),
            EntityQuery::SwimAmount if changing => {
                Some(Value::Number((self.clock / 1000.0).fract()))
            }
            _ => None,
        }
    }
}

fn state_pack() -> EntityPack {
    let bones: Vec<String> = (0..BONES)
        .map(|bone| {
            format!(
                r#"{{"name":"b{bone}","pivot":[0,0,0],"cubes":[{{"origin":[0,0,0],"size":[1,1,1],"uv":[0,0]}}]}}"#
            )
        })
        .collect();
    let bones = bones.join(",");
    let channels: Vec<String> = (0..BONES)
        .map(|bone| {
            format!(
                r#""b{bone}":{{"rotation":["math.sin(q.life_time * 90 + {bone}) * 20","math.cos(q.life_time * 90) * 10",0]}}"#
            )
        })
        .collect();
    let channels = channels.join(",");
    let animations = format!(
        r#"{{"format_version":"1.8.0","animations":{{"animation.mob.a":{{"loop":true,"bones":{{{channels}}}}},"animation.mob.b":{{"loop":true,"bones":{{"b0":{{"scale":"math.random(0.9, 1.1)"}}}}}}}}}}"#
    );
    let geometry = format!(
        r#"{{"format_version":"1.12.0","minecraft:geometry":[{{"description":{{"identifier":"geometry.mob","texture_width":16,"texture_height":16}},"bones":[{bones}]}}]}}"#
    );
    let entity = r#"{"minecraft:client_entity":{"description":{"identifier":"test:mob","geometry":{"default":"geometry.mob"},"textures":{"default":"t"},"animations":{"a":"animation.mob.a","b":"animation.mob.b"},"scripts":{"animate":["a","b"]},"render_controllers":["controller.render.t"]}}}"#;
    let controller = r#"{"render_controllers":{"controller.render.t":{"geometry":"Geometry.default","textures":["Texture.default"]}}}"#;
    let pack = EntityPack::load(
        [
            ("entity/mob.entity.json", entity),
            ("geometry/mob.json", geometry.as_str()),
            ("animations/mob.animation.json", animations.as_str()),
            ("render_controllers/mob.json", controller),
        ],
        &PropertyDeclarations::default(),
    );
    assert!(pack.diagnostics.is_empty(), "{:?}", pack.diagnostics);
    pack
}

fn bench_rig(
    c: &mut Criterion,
    name: &str,
    pack: &EntityPack,
    identifier: &str,
    weight_inputs: WeightInputs,
) {
    let library = EntityLibrary::build(&pack.sources(), &[], 2048);
    let rig = pack.entity(identifier).and_then(|(definition, entity)| {
        let tables = library.definitions.get(definition)?;
        Some((entity, tables.program.as_ref().ok()?))
    });
    assert!(rig.is_some(), "{identifier} has no pose program");
    let Some((entity, program)) = rig else {
        return;
    };
    let state = StateRecord::default();
    let mut mobs: Vec<EntityAnimation> = (0..MOBS as u64)
        .map(|seed| EntityAnimation::new(&entity.rig, seed))
        .collect();
    let (mut vm, mut pose) = (ScalarVm::new(), Pose::new(&entity.rig));
    let mut record = Vec::new();
    let mut clock = 0.0;
    let mut group = c.benchmark_group(name);
    group.throughput(Throughput::Elements(MOBS as u64));
    group.bench_function("update", |b| {
        b.iter(|| {
            clock += 0.25;
            for animation in &mut mobs {
                animation.update(
                    &entity.rig,
                    &mut vm,
                    clock,
                    &Frame {
                        clock,
                        weight_inputs,
                    },
                );
            }
            black_box(&mobs);
        });
    });
    group.bench_function("update_and_record", |b| {
        b.iter(|| {
            clock += 0.25;
            for animation in &mut mobs {
                animation.update(
                    &entity.rig,
                    &mut vm,
                    clock,
                    &Frame {
                        clock,
                        weight_inputs,
                    },
                );
                input_record(
                    InputFrame {
                        layout: &program.inputs,
                        rig: &entity.rig,
                        state: &state,
                        clock,
                    },
                    animation,
                    &mut vm,
                    &mut pose,
                    &mut record,
                );
                black_box(&record);
            }
        });
    });
    group.finish();
}

fn benches(c: &mut Criterion) {
    bench_rig(
        c,
        "state_scale",
        &state_pack(),
        "test:mob",
        WeightInputs::Held,
    );
    let shipped = EntityPack::repository(&PropertyDeclarations::default());
    let player = "minecraft:player";
    bench_rig(c, "player", &shipped, player, WeightInputs::Held);
    bench_rig(
        c,
        "player_changing_weights",
        &shipped,
        player,
        WeightInputs::Changing,
    );
}

criterion_group!(input_record_benches, benches);
criterion_main!(input_record_benches);
