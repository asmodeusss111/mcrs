use crate::MinecraftEntity;
use crate::client_view_distance::clamp_view_distance;
use crate::dimension_change::Arrival;
use crate::enter_level_packets::enter_level_packets;
use crate::minecraft_entity::EntityBundle;
use crate::op_level::AnnouncedOpLevel;
use crate::persistence;
use crate::persistence::PersistedSnapshotExt;
use bevy_ecs::bundle::Bundle;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::{MessageReader, MessageWriter};
use bevy_ecs::prelude::{Commands, Query, Res, SystemSet, With};
use bevy_ecs::system::SystemParam;
use bevy_ecs::world::World;
use bevy_math::DVec3;
use mcrs_minecraft_dimension_key::registry_keys::Dimension as DimensionKey;
use mcrs_minecraft_engine_bus::{
    GameTime, OutboundPlayerPacket, PacketPayload, set_time_payload, to,
};
use mcrs_minecraft_engine_column_lifecycle::SimulationDistance;
use mcrs_minecraft_engine_dimension::{Dimension, DimensionTypeId, GameRules, InDimension};
use mcrs_minecraft_engine_entity::{Player, Rotation, Transform};
use mcrs_minecraft_engine_player_state::{
    ListedGameMode, PlayerFileState, TeleportState, abilities, player_network_id,
};
use mcrs_minecraft_engine_session::{Owner, PlayerViewDistance, SentChunkView};
use mcrs_minecraft_engine_shared::{
    DefaultGameMode, DefaultOpLevel, GameProfile, InboundPlayerSpawn, OpLevelAnnounced, OpList,
    OutboundPlayerAttached, PersistedSnapshot, PlayerFlying, PlayerOpLevel, SavedSpawn,
    SpawnOverride,
};
use mcrs_minecraft_engine_tick::TickState;
use mcrs_minecraft_entity_key::EntityUuid;
use mcrs_minecraft_environment::{AdvanceTime, WorldClocks};
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode};
use mcrs_minecraft_game_rule_key::game_rule_keys::GameRule;
use mcrs_minecraft_protocol::VarInt;
use mcrs_minecraft_protocol_clientbound::clientbound::{
    ClientboundLogin, ClientboundPlayerAbilities,
};
use mcrs_minecraft_protocol_field::player::PlayerSpawnInfo;
use mcrs_minecraft_resource::ResourceKeyBuf;
use tracing::{debug, info};

#[derive(Bundle, Default)]
struct PlayerBundle {
    teleport_state: TeleportState,
    view_distance: PlayerViewDistance,
    game_mode: PlayerGameMode,
    flying: PlayerFlying,
    op_level: PlayerOpLevel,
    listed_game_mode: ListedGameMode,
    announced_op_level: AnnouncedOpLevel,
    file_state: PlayerFileState,
    marker: Player,
}

#[derive(SystemParam)]
pub(crate) struct WorldTime<'w> {
    game_time: Res<'w, GameTime>,
    clocks: Option<Res<'w, WorldClocks>>,
    advance_time: Option<Res<'w, AdvanceTime>>,
}

const VIEW_DISTANCE_FALLBACK: u8 = 2;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InboundPlayerSpawnSet;

#[expect(
    clippy::too_many_lines,
    reason = "one join writes the entity, its snapshot and its packets in the order the client reads them"
)]
pub(crate) fn consume_inbound_player_spawn(
    mut reader: MessageReader<InboundPlayerSpawn>,
    mut attached: MessageWriter<OutboundPlayerAttached>,
    mut packet_writer: MessageWriter<OutboundPlayerPacket>,
    dims: Query<(Entity, &ResourceKeyBuf<DimensionKey>, &DimensionTypeId), With<Dimension>>,
    mut commands: Commands,
    simulation_distance: Res<SimulationDistance>,
    default_game_mode: Res<DefaultGameMode>,
    spawn_override: Option<Res<SpawnOverride>>,
    ops: Res<OpList>,
    default_op_level: Res<DefaultOpLevel>,
    mut announced_levels: MessageWriter<OpLevelAnnounced>,
    world_time: WorldTime,
    game_rules: Option<Res<GameRules>>,
    saved_spawn: Option<Res<SavedSpawn>>,
    tick_state: Option<Res<TickState>>,
) {
    for spawn in reader.read() {
        let Some((dim, dim_key, dimension_type)) = dims.iter().next() else {
            continue;
        };
        let Some(profile) = spawn.snapshot.profile() else {
            tracing::error!(session = ?spawn.session, "the join snapshot has no profile; the player is not spawned");
            continue;
        };
        let transform = join_transform(&spawn.snapshot, saved_spawn.as_deref());
        let client_info = spawn.snapshot.client_info();
        let view_distance = spawn.snapshot.view_distance().map_or_else(
            || PlayerViewDistance {
                distance: clamp_view_distance(
                    client_info
                        .as_ref()
                        .map_or(VIEW_DISTANCE_FALLBACK, |info| info.view_distance),
                ),
                ..Default::default()
            },
            |view| PlayerViewDistance {
                distance: clamp_view_distance(view.distance),
                ..view
            },
        );
        let op_level = ops.level_of(&profile.id, *default_op_level);
        let arrival = Arrival::absolute(transform);
        let mut teleport_state = TeleportState::default();
        let login_teleport_id = teleport_state.sent(arrival.transform, *world_time.game_time);
        let new_entity = spawn_player_entity(
            commands.reborrow(),
            spawn,
            dim,
            arrival.transform,
            view_distance,
            op_level,
            default_game_mode.0,
            profile.clone(),
        );
        commands.entity(new_entity).insert(teleport_state);
        if let Some(info) = client_info {
            commands.entity(new_entity).insert(info);
        }
        let joined = spawn.snapshot.clone();
        commands.queue(move |world: &mut World| {
            persistence::apply_join_snapshot(world, new_entity, &joined);
        });
        let session = spawn.session;
        let wire_id = player_network_id(session);
        let spawn_pos = arrival.transform.translation;

        info!(
            "{} logged in with entity id {wire_id} in {dim_key} at ({:.2}, {:.2}, {:.2})",
            profile.username, spawn_pos.x, spawn_pos.y, spawn_pos.z
        );
        debug!(
            player = wire_id,
            ?session,
            "emit_play_login: emitting play ClientboundLogin for newly-materialized in-dim entity"
        );

        packet_writer.write(to(
            session,
            login_packet(
                spawn,
                wire_id,
                PlayerSpawnInfo::new(dimension_type.0, dim_key.clone(), default_game_mode.0),
                view_distance.distance,
                simulation_distance.horizontal,
                game_rules
                    .as_deref()
                    .is_none_or(|rules| !rules.is_on(GameRule::ImmediateRespawn)),
            ),
        ));
        let overridden = spawn_override.is_some();
        enter_level_packets(
            session,
            op_level,
            arrival.position_packet(login_teleport_id),
            join_flight(
                commands.reborrow(),
                new_entity,
                &spawn.snapshot,
                &default_game_mode,
                overridden,
            ),
            set_time_payload(
                *world_time.game_time,
                world_time
                    .clocks
                    .as_deref()
                    .unwrap_or(&WorldClocks::default()),
                world_time
                    .advance_time
                    .as_deref()
                    .is_none_or(|advance| advance.0),
            ),
            tick_state.as_deref().copied(),
            |packet| {
                packet_writer.write(packet);
            },
        );

        announced_levels.write(OpLevelAnnounced {
            player: new_entity,
            session,
            level: op_level,
        });
        attached.write(OutboundPlayerAttached {
            session,
            game_mode: persistence::saved_game_mode(&spawn.snapshot).unwrap_or(default_game_mode.0),
        });
    }
}

fn join_transform(snapshot: &PersistedSnapshot, saved_spawn: Option<&SavedSpawn>) -> Transform {
    if let Some(transform) = snapshot.transform() {
        return transform;
    }
    let [x, y, z] = saved_spawn.map_or([0; 3], |spawn| spawn.0.pos);
    let [yaw, pitch] = snapshot.rotation().ok().flatten().unwrap_or_default();
    Transform {
        translation: DVec3::new(f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5),
        rotation: Rotation::new(yaw, pitch),
    }
}

fn join_flight(
    mut commands: Commands,
    player: Entity,
    snapshot: &PersistedSnapshot,
    default_mode: &DefaultGameMode,
    flying: bool,
) -> ClientboundPlayerAbilities {
    let mode = persistence::saved_game_mode(snapshot).unwrap_or(default_mode.0);
    let abilities = abilities(mode, PlayerFlying(flying));
    if flying {
        commands
            .entity(player)
            .insert(PlayerFlying(abilities.flying));
    }
    abilities
}

fn login_packet(
    spawn: &InboundPlayerSpawn,
    wire_id: i32,
    player_spawn_info: PlayerSpawnInfo,
    view_distance: u8,
    simulation_distance: u8,
    show_death_screen: bool,
) -> PacketPayload {
    PacketPayload::PlayerLogin(ClientboundLogin {
        player_id: wire_id,
        hardcore: false,
        dimensions: spawn.dimensions.to_vec(),
        max_players: VarInt(100),
        chunk_radius: VarInt(i32::from(view_distance)),
        simulation_distance: VarInt(i32::from(simulation_distance)),
        reduced_debug_info: false,
        show_death_screen,
        do_limited_crafting: false,
        player_spawn_info,
        online_mode: false,
        enforces_secure_chat: false,
    })
}

fn spawn_player_entity(
    mut commands: Commands<'_, '_>,
    spawn: &InboundPlayerSpawn,
    dim: Entity,
    transform: Transform,
    view_distance: PlayerViewDistance,
    op_level: PlayerOpLevel,
    game_mode: GameMode,
    profile: GameProfile,
) -> Entity {
    commands
        .spawn((
            EntityBundle {
                minecraft_entity: MinecraftEntity,
                dimension: InDimension(dim),
                transform,
                uuid: EntityUuid(profile.id),
            },
            PlayerBundle {
                game_mode: PlayerGameMode(game_mode),
                op_level,
                listed_game_mode: ListedGameMode(game_mode),
                announced_op_level: AnnouncedOpLevel(op_level),
                view_distance,
                ..Default::default()
            },
            SentChunkView::default(),
            Owner(spawn.session),
            profile,
        ))
        .id()
}
