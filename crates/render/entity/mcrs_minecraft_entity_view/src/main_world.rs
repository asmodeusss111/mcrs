use bevy::ecs::query::QueryItem;
use bevy::prelude::*;
use mcrs_minecraft_entity_animation::{EntityAnimation, EntityProperties, EntityQuery, Pose};
use mcrs_minecraft_entity_kind::FireImmune;
use mcrs_minecraft_entity_visual::{
    ClientEntity, Equipment, EquippableAsset, HURT_TICKS, Living, Motion, PlayerPoseTicks,
    SyncedData, TickRun,
};
use mcrs_minecraft_entity_visual_frame::{
    EntityLight, RenderInputs, RenderInputsQuery, SleepingBed, TickVelocity,
};
use mcrs_minecraft_item_equipment::EquipmentSlot;
use mcrs_minecraft_item_equipment::Equippable;
use mcrs_minecraft_item_shape::Holds;
use mcrs_minecraft_item_stack::{Count, ItemTemplate, Kind};
use mcrs_minecraft_item_table::{ItemTable, StackWithTable};
use mcrs_minecraft_motion_state::Age;
use mcrs_minecraft_render_controller::{RenderQuery, TextureChoice};
use mcrs_molang::{Value, string_hash};
use mcrs_molang_vm::ScalarVm;

use crate::entity_assets::{EntityAssets, TickProperties, texture_identifier};
use crate::entity_views::EntityViews;
use crate::frame_posed::FramePosed;
use crate::player_skin::{PlayerModel, SkinSlot, skin_entry};
use crate::slot_upload::{Freshness, SlotArena};
use mcrs_minecraft_entity_library::{
    CULL_FULL_RIG_ONLY, CULL_VALID, CullRecord, FrameQueries, InputFrame, MAX_LAYERS, STATE_BABY,
    STATE_DYING, STATE_HIDDEN_SHIFT, STATE_STOPPED, TickRecord, VariantEntry, f16_up, input_record,
    pose_name,
};

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EntitySlot {
    pub slot: u32,
    pub definition: u16,
}

#[derive(Component, Clone, Debug)]
pub struct CpuAnimation(pub EntityAnimation);

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct FrameAnimated;

#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct RecordedClips(pub Vec<RecordedClip>);

#[derive(Clone, Debug, PartialEq)]
pub struct RecordedClip {
    pub entry: String,
    pub elapsed_ticks: f32,
}

#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct EntityClock {
    pub tick: u32,
    pub partial_tick: f32,
}

#[derive(Resource, Default)]
pub(crate) struct EntityVm {
    vm: ScalarVm,
    pose: Pose,
    record: Vec<f32>,
}

const MOVEMENT_MARGIN: f32 = 0.25;
const NEVER_HURT: f32 = -1.0e9;

pub(crate) fn advance_clock(mut clock: ResMut<EntityClock>) {
    clock.tick = clock.tick.wrapping_add(1);
}

pub(crate) fn frame_clock(time: Res<Time<Fixed>>, mut clock: ResMut<EntityClock>) {
    let partial = time.overstep_fraction().clamp(0.0, 1.0);
    if clock.partial_tick != partial {
        clock.partial_tick = partial;
    }
}

pub(crate) fn assign_slots(
    mut commands: Commands,
    assets: Option<Res<EntityAssets>>,
    mut arena: ResMut<SlotArena>,
    entities: Query<(Entity, &ClientEntity), Without<EntitySlot>>,
) {
    let Some(assets) = assets else {
        return;
    };
    let input_values = assets.library.input_values();
    if arena.input_values() != input_values {
        arena.set_input_values(input_values);
    }
    for (entity, client) in &entities {
        let Some(&definition) = assets.kinds.get(&client.kind) else {
            continue;
        };
        let slot = arena.allocate();
        commands.entity(entity).insert(EntitySlot {
            slot,
            definition: definition as u16,
        });
    }
}

pub(crate) fn add_animation(
    added: On<Add<EntitySlot>>,
    mut commands: Commands,
    assets: Option<Res<EntityAssets>>,
    slots: Query<(&EntitySlot, &ClientEntity)>,
) {
    let (Some(assets), Ok((slot, client))) = (assets, slots.get(added.entity)) else {
        return;
    };
    let definition = usize::from(slot.definition);
    let program = assets
        .library
        .definitions
        .get(definition)
        .and_then(|tables| tables.program.as_ref().ok());
    if let (Some(program), Some(entry)) = (program, assets.pack.entities.get(definition))
        && program.inputs.is_used()
    {
        let mut entity = commands.entity(added.entity);
        entity.insert(CpuAnimation(EntityAnimation::new(
            &entry.rig,
            u64::from(client.network_id.cast_unsigned()),
        )));
        if program.inputs.needs_frame_update(&entry.rig) {
            entity.insert(FrameAnimated);
        }
    }
}

pub(crate) fn release_slot(
    removed: On<Remove<EntitySlot>>,
    slots: Query<&EntitySlot>,
    mut arena: ResMut<SlotArena>,
) {
    if let Ok(slot) = slots.get(removed.entity) {
        arena.release(slot.slot);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Facing {
    body_yaw: f32,
    head_yaw: f32,
    walk_position: f32,
    walk_speed: f32,
}

impl Facing {
    fn of(motion: &Motion, living: Option<&Living>, dying: bool) -> Self {
        match living {
            Some(living) if !dying => Self {
                body_yaw: living.body_yaw,
                head_yaw: living.head_yaw,
                walk_position: living.walk.position * living.walk.scale,
                walk_speed: living.walk.speed.current,
            },
            Some(living) => Self {
                body_yaw: living.body_yaw,
                head_yaw: living.head_yaw,
                ..Self::default()
            },
            None => Self {
                body_yaw: motion.current.yaw,
                head_yaw: motion.current.yaw,
                ..Self::default()
            },
        }
    }
}

type TickInputs = (
    Ref<'static, EntitySlot>,
    &'static ClientEntity,
    &'static Motion,
    &'static Age,
    Option<&'static Living>,
    &'static SyncedData,
    Option<&'static EntityLight>,
    Option<&'static EntityViews>,
    Has<FramePosed>,
    &'static TickRun,
);

type TickChanged = Or<(
    Changed<TickRun>,
    Changed<Motion>,
    Changed<Living>,
    Changed<Age>,
    Changed<SyncedData>,
    Changed<EntityLight>,
    Changed<EntityViews>,
    Added<EntitySlot>,
)>;

fn write_entity_tick(
    clock: EntityClock,
    assets: &EntityAssets,
    arena: &mut SlotArena,
    (slot, client, motion, age, living, data, light, views, posed, run): (
        Ref<EntitySlot>,
        &ClientEntity,
        &Motion,
        &Age,
        Option<&Living>,
        &SyncedData,
        Option<&EntityLight>,
        Option<&EntityViews>,
        bool,
        &TickRun,
    ),
) {
    let position = motion.current.position;
    let block = position.floor();
    let fraction = ((position - block) * 65536.0)
        .as_uvec3()
        .min(glam::UVec3::splat(65535));
    let dying = data.is_dying();
    let facing = Facing::of(motion, living, dying);
    let pitch = (motion.current.pitch / 180.0 * 32767.0)
        .round()
        .clamp(-32767.0, 32767.0) as i16;
    let block = block.as_ivec3();
    let record = TickRecord {
        block: block.to_array(),
        fraction: [fraction.x as u16, fraction.y as u16, fraction.z as u16],
        body_yaw: TickRecord::turn_from_degrees(facing.body_yaw),
        head_yaw: TickRecord::turn_from_degrees(facing.head_yaw),
        pitch,
        walk_position: facing.walk_position.to_bits(),
        walk_speed: facing.walk_speed.to_bits(),
    };
    let fresh = slot.is_added();
    arena.write_tick(
        slot.slot,
        age.get(),
        record,
        if fresh || posed {
            Freshness::Fresh
        } else {
            Freshness::Carried
        },
    );

    let scale = data.scale as f32;
    let radius = assets
        .radii
        .get(usize::from(slot.definition))
        .copied()
        .unwrap_or(1.0)
        * scale
        + MOVEMENT_MARGIN;
    let death_time = living.map_or(0, |living| living.death_time);
    arena.write_cull(
        slot.slot,
        CullRecord {
            block: block.to_array(),
            radius: f16_up(radius),
            flags: CULL_VALID
                | views.copied().unwrap_or(EntityViews::WORLD).cull_flags()
                | if death_time > 0 || data.upside_down {
                    CULL_FULL_RIG_ONLY
                } else {
                    0
                },
        },
    );

    let Some(mut state) = arena.state(slot.slot).copied() else {
        return;
    };
    let age_now = age.get() as i32;
    state.clock_offset = clock.tick as i32 - age_now;
    state.hurt_start = match living {
        Some(living) if living.hurt_time > 0 => {
            (age_now - (HURT_TICKS as i32 - living.hurt_time as i32)) as f32
        }
        _ if fresh => NEVER_HURT,
        _ => state.hurt_start,
    };
    match run {
        TickRun::Ticks => state.flags &= !STATE_STOPPED,
        TickRun::Stopped => state.flags |= STATE_STOPPED,
    }
    if death_time > 0 {
        state.flags |= STATE_DYING;
        state.death_start = (age_now - death_time as i32) as f32;
    } else {
        state.flags &= !STATE_DYING;
    }
    state.scale = f16_up(scale);
    let light = light.copied().unwrap_or(EntityLight::OPEN_SKY);
    state.sky_light = light.sky.min(15);
    state.block_light = if data.is_on_fire(FireImmune::of(client.kind)) {
        15
    } else {
        light.block.min(15)
    };
    arena.write_state(slot.slot, state);
}

pub(crate) fn write_ticks(
    clock: Res<EntityClock>,
    assets: Option<Res<EntityAssets>>,
    mut arena: ResMut<SlotArena>,
    entities: Query<TickInputs, TickChanged>,
) {
    let Some(assets) = assets else {
        return;
    };
    for entity in &entities {
        write_entity_tick(*clock, &assets, &mut arena, entity);
    }
}

fn equipment_asset(
    equipment: Option<&Equipment>,
    slot: EquipmentSlot,
    items: Option<&ItemTable>,
) -> Option<String> {
    match equipment?.asset(slot) {
        EquippableAsset::None => None,
        EquippableAsset::Patched(asset) => Some(asset.to_string()),
        EquippableAsset::ItemDefault(item) => {
            let template = ItemTemplate::new(Kind(item.number()), Count::ONE);
            let stack = StackWithTable::of_template(&template, items?);
            let equippable: Equippable<'_> = stack.get()?;
            equippable.asset_id.as_ref().map(ToString::to_string)
        }
    }
}

fn render_query(
    query: &RenderQuery,
    assets: &EntityAssets,
    variant: Option<VariantEntry>,
    data: &SyncedData,
    equipment: Option<&Equipment>,
    items: Option<&ItemTable>,
    properties: TickProperties<'_>,
) -> Option<Value> {
    let flag = |value: bool| Value::Number(if value { 1.0 } else { 0.0 });
    let text = |value: &str| Value::String(string_hash(value));
    let empty = || Value::String(string_hash(""));
    Some(match query {
        RenderQuery::Entity(EntityQuery::IsBaby) => flag(data.baby),
        RenderQuery::Entity(EntityQuery::Variant) => {
            Value::Number(variant.map_or(0.0, |variant| variant.id))
        }
        RenderQuery::Entity(EntityQuery::VariantIdentifier) => {
            variant.map_or_else(empty, |variant| Value::String(variant.identifier))
        }
        RenderQuery::Entity(EntityQuery::VariantAsset) => {
            variant.map_or_else(empty, |variant| Value::String(variant.asset))
        }
        RenderQuery::Entity(EntityQuery::VariantModel) => {
            variant.map_or_else(empty, |variant| Value::String(variant.model))
        }
        RenderQuery::Entity(EntityQuery::Pose) => text(pose_name(data.pose)),
        RenderQuery::Entity(EntityQuery::IsSaddled) => {
            flag(equipment.is_some_and(Equipment::is_saddled))
        }
        RenderQuery::Entity(EntityQuery::IsAlive) => flag(!data.is_dying()),
        RenderQuery::Entity(EntityQuery::Property(id)) => properties.value(*id),
        RenderQuery::Entity(EntityQuery::HasProperty(id)) => {
            flag(id.is_some_and(|id| properties.has(id)))
        }
        RenderQuery::EquipmentTexture { slot, layer } => {
            let asset = slot
                .parse::<EquipmentSlot>()
                .ok()
                .and_then(|slot| equipment_asset(equipment, slot, items));
            let texture = asset.and_then(|asset| assets.equipment_texture(asset, layer.clone()));
            text(texture.unwrap_or(""))
        }
        RenderQuery::Entity(_) => Value::Number(0.0),
    })
}

type LayerInputs = (
    &'static EntitySlot,
    &'static ClientEntity,
    &'static SyncedData,
    Option<&'static Equipment>,
    Option<&'static PlayerModel>,
    Option<&'static SkinSlot>,
    Option<&'static EntityProperties>,
    &'static TickRun,
    &'static Age,
);

fn tick_age(run: &TickRun, age: &Age) -> Option<u32> {
    (*run == TickRun::Ticks).then(|| age.get())
}

struct LayerWriters<'a> {
    assets: &'a EntityAssets,
    items: Option<&'a ItemTable>,
    vm: &'a mut EntityVm,
    arena: &'a mut SlotArena,
    written_properties: &'a mut Vec<Option<u64>>,
}

fn write_entity_layers(
    writers: &mut LayerWriters<'_>,
    (slot, client, data, equipment, model, skin_slot, properties, run, age): QueryItem<
        '_,
        '_,
        LayerInputs,
    >,
) {
    let assets = writers.assets;
    let properties = TickProperties {
        held: properties,
        age: tick_age(run, age),
    };
    let (Some(entity), Some(tables)) = (
        assets.pack.entities.get(usize::from(slot.definition)),
        assets.library.definitions.get(usize::from(slot.definition)),
    ) else {
        return;
    };
    let variant = match model {
        Some(model) => Some(skin_entry(*model, skin_slot, assets)),
        None => assets
            .variant(client.kind, data.variant)
            .map(|variant| variant.entry(data.baby)),
    };
    let choices = entity.controllers.evaluate(&mut writers.vm.vm, |query| {
        render_query(
            query,
            assets,
            variant,
            data,
            equipment,
            writers.items,
            properties,
        )
    });
    let Some(mut state) = writers.arena.state(slot.slot).copied() else {
        return;
    };
    state.definition = slot.definition;
    state.layer_mask = 0;
    state.layers = [[0; 2]; MAX_LAYERS];
    let mut hidden = 0u16;
    for (layer, choice) in choices.iter().take(MAX_LAYERS).enumerate() {
        let Some(Some(model)) = tables.models.get(choice.geometry) else {
            continue;
        };
        let texture = match choice.texture {
            TextureChoice::Identifier(hash) => assets.texture(hash),
            TextureChoice::Named(short) => {
                let path = entity
                    .resources
                    .textures
                    .get(short)
                    .map(|(_, path)| path.as_str());
                assets.texture(string_hash(&texture_identifier(path.unwrap_or(""))))
            }
        };
        if let Some(target) = state.layers.get_mut(layer) {
            *target = [*model, texture];
        }
        state.layer_mask |= 1 << layer;
        hidden |= tables.hidden_mask(choice);
    }
    state.flags = (state.flags & 0xffff & !STATE_BABY)
        | if data.baby { STATE_BABY } else { 0 }
        | (u32::from(hidden) << STATE_HIDDEN_SHIFT);
    state.section = u32::MAX;
    state.input = u32::MAX;
    if tables
        .program
        .as_ref()
        .is_ok_and(|program| program.inputs.is_used())
    {
        state.input = slot.slot;
    }
    writers.arena.write_state(slot.slot, state);
    if let Some(read) = assets.layer_properties(slot.definition, properties) {
        let at = slot.slot as usize;
        if writers.written_properties.len() <= at {
            writers.written_properties.resize(at + 1, None);
        }
        if let Some(written) = writers.written_properties.get_mut(at) {
            *written = Some(read);
        }
    }
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "the controllers allocate only for an entity whose data, equipment, model, skin or read properties changed, or after an asset reload"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(10))]
pub(crate) fn write_layers(
    assets: Option<Res<EntityAssets>>,
    items: Option<Res<ItemTable>>,
    mut vm: ResMut<EntityVm>,
    mut arena: ResMut<SlotArena>,
    mut last_generation: Local<Option<u32>>,
    mut removed_models: RemovedComponents<PlayerModel>,
    mut removed_slots: RemovedComponents<SkinSlot>,
    changed: Query<
        LayerInputs,
        Or<(
            Changed<SyncedData>,
            Changed<Equipment>,
            Added<EntitySlot>,
            Changed<PlayerModel>,
            Changed<SkinSlot>,
        )>,
    >,
    holds_properties: Query<
        LayerInputs,
        (
            With<EntityProperties>,
            Or<(Changed<EntityProperties>, Changed<Age>, Changed<TickRun>)>,
        ),
    >,
    mut removed_properties: RemovedComponents<EntityProperties>,
    mut written_properties: Local<Vec<Option<u64>>>,
    all: Query<LayerInputs>,
) {
    let Some(assets) = assets else {
        return;
    };
    let rebuilt = *last_generation != Some(assets.generation);
    *last_generation = Some(assets.generation);
    let mut writers = LayerWriters {
        assets: &assets,
        items: items.as_deref(),
        vm: &mut vm,
        arena: &mut arena,
        written_properties: &mut written_properties,
    };
    if rebuilt {
        for entity in &all {
            write_entity_layers(&mut writers, entity);
        }
    } else {
        for entity in &changed {
            write_entity_layers(&mut writers, entity);
        }
        let removed = removed_models
            .read()
            .chain(removed_slots.read())
            .chain(removed_properties.read());
        for entity in removed {
            if !changed.contains(entity)
                && let Ok(row) = all.get(entity)
            {
                write_entity_layers(&mut writers, row);
            }
        }
        for row in &holds_properties {
            let (slot, .., properties, run, age) = row;
            let read = assets.layer_properties(
                slot.definition,
                TickProperties {
                    held: properties,
                    age: tick_age(run, age),
                },
            );
            let written = writers.written_properties.get(slot.slot as usize);
            if read.is_some() && written != Some(&read) {
                write_entity_layers(&mut writers, row);
            }
        }
    }
}

type InputRows = (
    Entity,
    &'static EntitySlot,
    &'static mut CpuAnimation,
    Option<&'static RecordedClips>,
    &'static TickRun,
    Option<&'static EntityProperties>,
    RenderInputsQuery,
);

type InputChanged = Or<(
    Added<EntitySlot>,
    Changed<TickRun>,
    Changed<Motion>,
    Changed<Age>,
    Changed<SyncedData>,
    Changed<Living>,
    Changed<Equipment>,
    Changed<RecordedClips>,
    Changed<PlayerPoseTicks>,
    Changed<TickVelocity>,
    Changed<SleepingBed>,
    Changed<PlayerModel>,
    Changed<EntityProperties>,
)>;

type FramePaced = Or<(With<FrameAnimated>, With<RecordedClips>)>;
type TickPaced = (Without<FrameAnimated>, Without<RecordedClips>);

struct InputWriters<'a> {
    assets: &'a EntityAssets,
    clock: EntityClock,
    vm: &'a mut EntityVm,
    arena: &'a mut SlotArena,
}

fn write_entity_input(
    writers: &mut InputWriters<'_>,
    slot: &EntitySlot,
    animation: &mut CpuAnimation,
    recorded: Option<&RecordedClips>,
    run: &TickRun,
    properties: Option<&EntityProperties>,
    inputs: RenderInputs<'_>,
) {
    let (Some(entity), Some(Ok(program))) = (
        writers
            .assets
            .pack
            .entities
            .get(usize::from(slot.definition)),
        writers
            .assets
            .library
            .definitions
            .get(usize::from(slot.definition))
            .map(|tables| tables.program.as_ref()),
    ) else {
        return;
    };
    let Some(state) = writers.arena.state(slot.slot).copied() else {
        return;
    };
    let frame = inputs.frame(run.partial_tick(writers.clock.partial_tick));
    let variant = writers
        .assets
        .variant(inputs.entity.kind, inputs.data.variant)
        .map(|variant| variant.entry(frame.baby));
    let source = FrameQueries {
        frame: &frame,
        variant,
        time_of_day: 0.0,
        in_water: false,
        properties,
        age: tick_age(run, inputs.age),
    };
    let EntityVm { vm, pose, record } = &mut *writers.vm;
    animation.0.update(&entity.rig, vm, frame.clock, &source);
    for clip in recorded.iter().flat_map(|recorded| &recorded.0) {
        if let Some(entry) = entity.rig.entry(&clip.entry) {
            animation.0.set_weight(entry, 1.0);
            animation
                .0
                .set_time(&entity.rig, entry, clip.elapsed_ticks / 20.0);
        }
    }
    input_record(
        InputFrame {
            layout: &program.inputs,
            rig: &entity.rig,
            state: &state,
            clock: frame.clock,
        },
        &mut animation.0,
        vm,
        pose,
        record,
    );
    writers.arena.write_input(slot.slot, record);
}

pub(crate) fn write_inputs(
    assets: Option<Res<EntityAssets>>,
    clock: Res<EntityClock>,
    mut vm: ResMut<EntityVm>,
    mut arena: ResMut<SlotArena>,
    mut last_generation: Local<Option<u32>>,
    dirty_frame: Query<(), (FramePaced, InputChanged)>,
    mut removed_properties: RemovedComponents<EntityProperties>,
    mut queries: ParamSet<(
        Query<InputRows, FramePaced>,
        Query<InputRows, (TickPaced, InputChanged)>,
        Query<InputRows, TickPaced>,
    )>,
) {
    let Some(assets) = assets else {
        return;
    };
    let rebuilt = *last_generation != Some(assets.generation);
    *last_generation = Some(assets.generation);
    let mut writers = InputWriters {
        assets: &assets,
        clock: *clock,
        vm: &mut vm,
        arena: &mut arena,
    };
    for (entity, slot, mut animation, recorded, run, properties, inputs) in &mut queries.p0() {
        if rebuilt
            || *run == TickRun::Ticks
            || animation.0.is_unsettled()
            || dirty_frame.contains(entity)
        {
            write_entity_input(
                &mut writers,
                slot,
                &mut animation,
                recorded,
                run,
                properties,
                RenderInputs::from(inputs),
            );
        }
    }
    if rebuilt {
        for (_, slot, mut animation, recorded, run, properties, inputs) in &mut queries.p2() {
            write_entity_input(
                &mut writers,
                slot,
                &mut animation,
                recorded,
                run,
                properties,
                RenderInputs::from(inputs),
            );
        }
    } else {
        for (_, slot, mut animation, recorded, run, properties, inputs) in &mut queries.p1() {
            write_entity_input(
                &mut writers,
                slot,
                &mut animation,
                recorded,
                run,
                properties,
                RenderInputs::from(inputs),
            );
        }
    }
    for entity in removed_properties.read() {
        if let Ok((_, slot, mut animation, recorded, run, properties, inputs)) =
            queries.p0().get_mut(entity)
        {
            if !animation.is_changed() {
                write_entity_input(
                    &mut writers,
                    slot,
                    &mut animation,
                    recorded,
                    run,
                    properties,
                    RenderInputs::from(inputs),
                );
            }
        } else if let Ok((_, slot, mut animation, recorded, run, properties, inputs)) =
            queries.p2().get_mut(entity)
            && !animation.is_changed()
        {
            write_entity_input(
                &mut writers,
                slot,
                &mut animation,
                recorded,
                run,
                properties,
                RenderInputs::from(inputs),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;
    use mcrs_minecraft_entity_animation::{PropertyDeclarations, PropertyKind};
    use mcrs_minecraft_entity_type_key::entity_type_keys::EntityType;
    use mcrs_molang::Literal;

    use super::*;
    use crate::slot_upload::SCATTER_FRESH;
    use crate::test_entity::living_entity;
    use crate::{EntityPasses, EntityViewPlugin};
    use mcrs_minecraft_entity_library::CULL_VIEWS_SHIFT;
    use mcrs_minecraft_entity_library::{EntityPack, TextureImage};

    #[test]
    fn the_cull_record_holds_the_views_and_a_frame_posed_entity_writes_fresh_ticks() {
        let mut assets = EntityAssets::default();
        let white = TextureImage {
            identifier: "test:white".into(),
            width: std::num::NonZero::new(16).unwrap(),
            height: 16,
            rgba: vec![255; 16 * 16 * 4],
        };
        assets.add_pack(
            EntityPack::repository(&PropertyDeclarations::default()),
            vec![white],
            2048,
        );
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, EntityViewPlugin))
            .insert_resource(assets);
        app.finish();
        app.insert_resource(EntityPasses(true));
        let world = app.world_mut().spawn(living_entity(EntityType::Pig)).id();
        let figure = app
            .world_mut()
            .spawn((
                living_entity(EntityType::Pig),
                EntityViews::FIGURE,
                FramePosed,
            ))
            .id();
        app.update();
        let slot = |app: &App, entity| app.world().get::<EntitySlot>(entity).unwrap().slot;
        let views = |app: &App, entity| {
            let cull = app.world().resource::<SlotArena>().cull(slot(app, entity));
            cull.map(|cull| cull.flags >> CULL_VIEWS_SHIFT)
        };
        assert_eq!(
            views(&app, world),
            Some(1),
            "no EntityViews is the world view"
        );
        assert_eq!(views(&app, figure), Some(2));

        app.world_mut().resource_mut::<SlotArena>().take_upload();
        for entity in [world, figure] {
            let mut motion = app.world_mut().get_mut::<Motion>(entity).unwrap();
            motion.current.position.x += 1.0;
        }
        app.update();
        let upload = app.world_mut().resource_mut::<SlotArena>().take_upload();
        let fresh = |entity| {
            let slot = slot(&app, entity);
            let entry = upload.ticks.iter().find(|entry| entry.slot == slot);
            entry.map(|entry| entry.tick & SCATTER_FRESH != 0)
        };
        assert_eq!(fresh(world), Some(false));
        assert_eq!(
            fresh(figure),
            Some(true),
            "a frame-posed tick record is fresh"
        );
    }

    fn white_texture() -> TextureImage {
        TextureImage {
            identifier: "test:white".into(),
            width: std::num::NonZero::new(16).unwrap(),
            height: 16,
            rgba: vec![255; 16 * 16 * 4],
        }
    }

    fn test_app(pack: EntityPack) -> App {
        let mut assets = EntityAssets::default();
        assets.add_pack(pack, vec![white_texture()], 2048);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, EntityViewPlugin))
            .insert_resource(assets)
            .insert_resource(Time::<Fixed>::from_hz(20.0))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(7)));
        app.finish();
        app.insert_resource(EntityPasses(true));
        app
    }

    fn spinner_pack(rotation: &str) -> EntityPack {
        const ENTITY: &str = r#"{"minecraft:client_entity": {"description": {"identifier": "minecraft:pig",
            "geometry": {"default": "geometry.spinner"}, "textures": {"default": "spinner"},
            "animations": {"spin": "animation.spinner.spin"},
            "scripts": {"initialize": ["v.speed = 90;"], "animate": ["spin"]},
            "render_controllers": ["controller.render.spinner"]}}}"#;
        const GEOMETRY: &str = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
            "description": {"identifier": "geometry.spinner", "texture_width": 16, "texture_height": 16},
            "bones": [{"name": "body", "pivot": [0, 0, 0]}]}]}"#;
        const CONTROLLERS: &str = r#"{"render_controllers": {"controller.render.spinner": {
            "geometry": "Geometry.default", "textures": ["Texture.default"]}}}"#;
        let animations = format!(
            r#"{{"format_version": "1.8.0", "animations": {{"animation.spinner.spin": {{
            "loop": true, "bones": {{"body": {{"rotation": ["{rotation}", 0, 0]}}}}}}}}}}"#
        );
        let pack = EntityPack::load(
            [
                ("entity/pig.entity.json", ENTITY),
                ("geometry/spinner.json", GEOMETRY),
                ("render_controllers/spinner.json", CONTROLLERS),
                ("animations/spinner.json", animations.as_str()),
            ],
            &PropertyDeclarations::default(),
        );
        assert!(pack.diagnostics.is_empty(), "{:?}", pack.diagnostics);
        pack
    }

    fn uploaded_inputs(app: &mut App) -> Vec<f32> {
        let upload = app.world_mut().resource_mut::<SlotArena>().take_upload();
        let ranges = upload.inputs.into_iter();
        ranges.flat_map(|range| range.records).collect()
    }

    fn evaluates_in_next_frame(app: &mut App, entity: Entity) -> bool {
        let evaluated = |app: &App| {
            let entity = app.world().entity(entity);
            entity.get_change_ticks::<CpuAnimation>().unwrap().changed
        };
        let partial = |app: &App| app.world().resource::<EntityClock>().partial_tick;
        let before = (evaluated(app), partial(app));
        app.update();
        assert_ne!(before.1, partial(app), "the frame moves the partial tick");
        before.0 != evaluated(app)
    }

    #[test]
    fn stopped_frame_animated_entity_evaluates_only_on_change() {
        let mut app = test_app(EntityPack::repository(&PropertyDeclarations::default()));
        let entity = app
            .world_mut()
            .spawn((living_entity(EntityType::Frog), TickRun::Stopped))
            .id();
        app.update();
        assert!(app.world().get::<FrameAnimated>(entity).is_some());
        assert!(!evaluates_in_next_frame(&mut app, entity));

        let mut living = app.world_mut().get_mut::<Living>(entity).unwrap();
        living.walk.speed.current = 0.4;
        assert!(evaluates_in_next_frame(&mut app, entity));
        assert!(!evaluates_in_next_frame(&mut app, entity));

        *app.world_mut().get_mut::<TickRun>(entity).unwrap() = TickRun::Ticks;
        assert!(evaluates_in_next_frame(&mut app, entity));
        assert!(evaluates_in_next_frame(&mut app, entity));
    }

    #[test]
    fn a_stopped_entity_runs_a_chain_of_transitions_and_then_settles() {
        const ENTITY: &str = r#"{"minecraft:client_entity": {"description": {"identifier": "minecraft:pig",
            "geometry": {"default": "geometry.chain"}, "textures": {"default": "chain"},
            "animations": {"a": "animation.chain.a", "main": "controller.animation.chain"},
            "scripts": {"animate": ["main"]},
            "render_controllers": ["controller.render.chain"]}}}"#;
        const GEOMETRY: &str = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
            "description": {"identifier": "geometry.chain", "texture_width": 16, "texture_height": 16},
            "bones": [{"name": "body", "pivot": [0, 0, 0]}]}]}"#;
        const RENDER: &str = r#"{"render_controllers": {"controller.render.chain": {
            "geometry": "Geometry.default", "textures": ["Texture.default"]}}}"#;
        const ANIMATIONS: &str = r#"{"format_version": "1.8.0", "animations": {"animation.chain.a": {
            "loop": true, "bones": {"body": {"rotation": ["q.life_time", 0, 0]}}}}}"#;
        const CONTROLLERS: &str = r#"{"format_version": "1.10.0", "animation_controllers": {
            "controller.animation.chain": {"states": {
                "default": {"animations": ["a"], "transitions": [{"second": "q.all_animations_finished"}]},
                "second": {"transitions": [{"third": "q.all_animations_finished"}]},
                "third": {}}}}}"#;
        let pack = EntityPack::load(
            [
                ("entity/pig.entity.json", ENTITY),
                ("geometry/chain.json", GEOMETRY),
                ("render_controllers/chain.json", RENDER),
                ("animations/chain.json", ANIMATIONS),
                ("animation_controllers/chain.json", CONTROLLERS),
            ],
            &PropertyDeclarations::default(),
        );
        assert!(pack.diagnostics.is_empty(), "{:?}", pack.diagnostics);
        let mut app = test_app(pack);
        let entity = app
            .world_mut()
            .spawn((living_entity(EntityType::Pig), TickRun::Stopped))
            .id();
        app.update();
        let evaluations = [(); 4].map(|()| evaluates_in_next_frame(&mut app, entity));
        assert_eq!(evaluations, [true, true, true, false]);
        let animation = &app.world().get::<CpuAnimation>(entity).unwrap().0;
        let rig = &app.world().resource::<EntityAssets>().pack.entities[0].rig;
        let state = animation.controller_state(rig, 0).map(|held| held.state);
        assert_eq!(state, Some(2));
    }

    #[test]
    fn the_layers_follow_the_value_of_the_tick_of_each_property_that_they_read() {
        const ENTITY: &str = r#"{"minecraft:client_entity": {"description": {"identifier": "minecraft:pig",
            "geometry": {"default": "geometry.read"}, "textures": {"default": "read"},
            "render_controllers": ["controller.render.read"]}}}"#;
        const GEOMETRY: &str = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
            "description": {"identifier": "geometry.read", "texture_width": 16, "texture_height": 16},
            "bones": [{"name": "body", "pivot": [0, 0, 0]}]}]}"#;
        const RENDER: &str = r#"{"render_controllers": {"controller.render.read": {
            "geometry": "Geometry.default",
            "textures": ["q.property('test:read') > 0 ? Texture.default : Texture.default"]}}}"#;
        let mut declarations = PropertyDeclarations::default();
        let [read, unread] = ["test:read", "test:unread"].map(|name| {
            declarations
                .declare(name, PropertyKind::SteppedNumber)
                .unwrap()
        });
        let pack = EntityPack::load(
            [
                ("entity/pig.entity.json", ENTITY),
                ("geometry/read.json", GEOMETRY),
                ("render_controllers/read.json", RENDER),
            ],
            &declarations,
        );
        assert!(pack.diagnostics.is_empty(), "{:?}", pack.diagnostics);
        let mut app = test_app(pack);
        let entity = app
            .world_mut()
            .spawn((
                living_entity(EntityType::Pig),
                TickRun::Ticks,
                EntityProperties::default(),
            ))
            .id();
        app.update();
        let slot = app.world().get::<EntitySlot>(entity).unwrap().slot;
        let mut writes_layers = |change: &dyn Fn(&mut EntityWorldMut)| {
            let mut arena = app.world_mut().resource_mut::<SlotArena>();
            let mut state = *arena.state(slot).unwrap();
            let written = state.layer_mask;
            state.layer_mask = 0;
            arena.write_state(slot, state);
            change(&mut app.world_mut().entity_mut(entity));
            app.update();
            let mut arena = app.world_mut().resource_mut::<SlotArena>();
            let mut state = *arena.state(slot).unwrap();
            let wrote = state.layer_mask != 0;
            state.layer_mask = written;
            arena.write_state(slot, state);
            wrote
        };
        let set = |id, value, age| {
            let declarations = &declarations;
            move |entity: &mut EntityWorldMut| {
                entity
                    .get_mut::<EntityProperties>()
                    .unwrap()
                    .set_at_age(declarations, id, Literal::Number(value), age)
                    .unwrap();
            }
        };
        let cases: [(&str, &dyn Fn(&mut EntityWorldMut), bool); 7] = [
            ("an unread property", &set(unread, 1.0, 0), false),
            ("a read property", &set(read, 1.0, 0), true),
            ("the same value", &set(read, 1.0, 0), false),
            ("an unread property again", &set(unread, 2.0, 0), false),
            ("a value for the next tick", &set(read, 5.0, 1), false),
            (
                "the tick of that value",
                &|entity| {
                    entity.insert(Age::new(1));
                },
                true,
            ),
            (
                "a replaced component",
                &|entity| {
                    *entity.get_mut::<EntityProperties>().unwrap() = EntityProperties::default();
                },
                true,
            ),
        ];
        for (name, change, expected) in cases {
            assert_eq!(writes_layers(change), expected, "{name}");
        }
    }

    #[test]
    fn tick_rate_entity_evaluates_only_on_change() {
        let mut app = test_app(spinner_pack("q.life_time * v.speed + q.hurt_time"));
        let entity = app
            .world_mut()
            .spawn((living_entity(EntityType::Pig), TickRun::Ticks))
            .id();
        app.update();
        assert!(!evaluates_in_next_frame(&mut app, entity));

        app.world_mut().get_mut::<Living>(entity).unwrap().hurt_time = 5;
        assert!(evaluates_in_next_frame(&mut app, entity));
        let record = uploaded_inputs(&mut app);
        assert!(
            record.contains(&5.0) && record.contains(&90.0),
            "{record:?}"
        );
        assert!(!evaluates_in_next_frame(&mut app, entity));
    }

    #[test]
    fn a_recorded_clip_holds_its_time_between_ticks() {
        const ELAPSED: f32 = 7.0;
        let mut app = test_app(spinner_pack("q.anim_time * 360 + q.hurt_time"));
        let entity = app
            .world_mut()
            .spawn((
                living_entity(EntityType::Pig),
                TickRun::Ticks,
                RecordedClips(vec![RecordedClip {
                    entry: "spin".into(),
                    elapsed_ticks: ELAPSED,
                }]),
            ))
            .id();
        app.update();
        for _ in 0..3 {
            app.update();
            let world = app.world();
            let clock = world.get::<Age>(entity).unwrap().get() as f32
                + world.resource::<EntityClock>().partial_tick;
            let record = uploaded_inputs(&mut app);
            assert!(
                record
                    .iter()
                    .any(|start| (clock - start - ELAPSED).abs() < 1e-3),
                "{record:?} at {clock}"
            );
        }
    }
}
