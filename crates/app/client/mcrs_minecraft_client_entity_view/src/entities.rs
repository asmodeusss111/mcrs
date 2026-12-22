use bevy::ecs::schedule::SystemCondition;
use bevy::prelude::*;
use bevy::render::renderer::RenderDevice;
use bevy::render::settings::WgpuLimits;
use mcrs_minecraft_block::definition::Blocks;
use mcrs_minecraft_client_column_cache::{ColumnChange, ColumnStore};
use mcrs_minecraft_client_entity::{ClientEntityMotion, TrackedVelocity};
use mcrs_minecraft_client_session::{SessionSet, session_boundary};
use mcrs_minecraft_engine_entity_motion_state::ticked;
use mcrs_minecraft_entity_animation::PropertyDeclarations;
use mcrs_minecraft_entity_render::EntityRenderPlugin;
use mcrs_minecraft_entity_type_key::entity_type_keys::EntityType;
use mcrs_minecraft_entity_view::{EntityAssets, EntityViewPlugin, entity_passes};
use mcrs_minecraft_entity_visual::{ClientEntity, ClientEntityTick, Living};
use mcrs_minecraft_entity_visual_frame::{EntityLightSystems, TickVelocity};
use mcrs_minecraft_motion_state::Age;
use mcrs_minecraft_registries::CurrentRegistries;
use mcrs_minecraft_resource_set::active_resource_set::ActiveResourceSet;

use crate::entity_light::{resample_relit_entities, write_entity_light};
use crate::sleeping_beds::{BedFacings, add_sleeping_bed, build_bed_facings, find_sleeping_beds};

pub struct ClientEntityRenderPlugin;

impl Plugin for ClientEntityRenderPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            EntityViewPlugin,
            EntityRenderPlugin,
            crate::player_skins::PlayerSkinsPlugin,
            crate::local_player_body::LocalPlayerBodyPlugin,
        ))
        .add_systems(
            Update,
            (
                clear_entity_assets
                    .in_set(SessionSet::Clear)
                    .run_if(session_boundary),
                build_entity_assets
                    .after(SessionSet::Clear)
                    .run_if(resource_exists::<CurrentRegistries>)
                    .run_if(resource_exists::<ActiveResourceSet>)
                    .run_if(entity_passes),
            ),
        )
        .configure_sets(PostUpdate, EntityLightSystems.after(ClientEntityMotion))
        .add_systems(
            FixedUpdate,
            (
                advance_tick_velocities.after(ClientEntityMotion),
                build_bed_facings.run_if(
                    resource_exists::<Blocks>
                        .and_then(resource_exists_and_changed::<CurrentRegistries>),
                ),
                find_sleeping_beds
                    .after(ClientEntityTick)
                    .run_if(resource_exists::<ColumnStore>)
                    .run_if(resource_exists::<BedFacings>),
            ),
        )
        .add_systems(
            PostUpdate,
            (
                write_entity_light,
                resample_relit_entities.run_if(resource_exists::<Messages<ColumnChange>>),
            )
                .chain()
                .in_set(EntityLightSystems)
                .run_if(resource_exists::<ColumnStore>),
        )
        .add_observer(add_tick_velocity)
        .add_observer(add_sleeping_bed);
    }
}

fn clear_entity_assets(mut commands: Commands) {
    commands.remove_resource::<EntityAssets>();
}

#[derive(Default)]
struct Built {
    registries: Option<bevy::ecs::change_detection::Tick>,
    generation: u32,
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::alloc_in_tick,
        reason = "builds the entity assets once for each change of the registries and returns early on every other run"
    )
)]
#[cfg_attr(mcrs_lint, mcrs::alloc_sites(235))]
fn build_entity_assets(
    mut commands: Commands,
    resources: Res<ActiveResourceSet>,
    registries: Res<CurrentRegistries>,
    properties: Res<PropertyDeclarations>,
    device: Option<Res<RenderDevice>>,
    mut built: Local<Built>,
) {
    let changed = registries.last_changed();
    if built.registries == Some(changed) {
        return;
    }
    built.registries = Some(changed);
    let array_layers = device.map_or(WgpuLimits::default().max_texture_array_layers, |device| {
        device.limits().max_texture_array_layers
    });
    built.generation = built.generation.wrapping_add(1);
    let entity_assets = EntityAssets::build(
        &resources,
        &registries,
        &properties,
        array_layers,
        built.generation,
    );
    entity_assets.log_built();
    commands.insert_resource(entity_assets);
}

fn add_tick_velocity(
    event: On<Add<TrackedVelocity>>,
    entities: Query<(&ClientEntity, &TrackedVelocity)>,
    mut commands: Commands,
) {
    let Ok((client, velocity)) = entities.get(event.entity) else {
        return;
    };
    if client.kind == EntityType::Player {
        commands
            .entity(event.entity)
            .insert_if_new(TickVelocity::new(velocity.value));
    }
}

fn advance_tick_velocities(
    mut entities: Populated<(Ref<Age>, &TrackedVelocity, &mut TickVelocity), With<Living>>,
) {
    for (age, velocity, mut tick_velocity) in &mut entities {
        if ticked(&age) {
            tick_velocity.advance(velocity.value);
        }
    }
}
