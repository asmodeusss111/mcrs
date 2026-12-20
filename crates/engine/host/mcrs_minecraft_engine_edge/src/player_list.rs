use bevy_app::{App, Plugin, Update};
use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::entity::Entity;
use bevy_ecs::lifecycle::Remove;
use bevy_ecs::message::MessageWriter;
use bevy_ecs::observer::On;
use bevy_ecs::prelude::{Changed, Commands, Component, Local, Populated, Query, Res, ResMut};
use bevy_ecs::resource::Resource;
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::world::{Mut, World};
use mcrs_minecraft_engine_bridge::{Departing, Latency, SessionConnection};
use mcrs_minecraft_engine_bus::{
    OutboundPlayerPacket, PacketPayload, PacketTarget, system_chat, to, to_target,
};
use mcrs_minecraft_engine_connection::ServerSideConnection;
use mcrs_minecraft_engine_host::HostNoticeSystems;
use mcrs_minecraft_engine_packet_events::Received;
use mcrs_minecraft_engine_session::{PlayerSession, SessionAnchors};
use mcrs_minecraft_engine_shared::{GameProfile, OutboundGameMode, OutboundPlayerAttached};
use mcrs_minecraft_game_mode::GameMode;
use mcrs_minecraft_protocol::configuration::ServerboundClientInformation as ConfigurationInformation;
use mcrs_minecraft_protocol::uuid::Uuid;
use mcrs_minecraft_protocol_clientbound::player_list::PlayerListEntry;
use mcrs_minecraft_protocol_serverbound::serverbound::ServerboundClientInformation as GameInformation;
use mcrs_minecraft_replication_codec::{
    ListedPlayer, game_mode_packet, hat_packet, join_packet, latency_entry, latency_packet,
    remove_packet,
};
use mcrs_minecraft_text::{Color, IntoText, RawText, Text};
use smallvec::SmallVec;

use crate::muxer_link::{self, Answers};
use crate::packet_delivery;

const LATENCY_PERIOD_TICKS: u32 = 600;

pub struct PlayerListPlugin;

impl Plugin for PlayerListPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PlayerList>();
        app.add_observer(leave);
        app.add_observer(configure_hat);
        app.add_observer(play_hat);
        app.add_systems(
            Update,
            (send_hats, send_latency.run_if(latency_due))
                .chain()
                .in_set(HostNoticeSystems::PlayerList),
        );
    }
}

#[derive(Resource, Debug, Default)]
pub(crate) struct PlayerList {
    entries: Vec<Entry>,
    departed: Vec<Departed>,
}

#[derive(Debug)]
struct Entry {
    session: PlayerSession,
    connection: Entity,
    profile: GameProfile,
    game_mode: GameMode,
}

#[derive(Debug)]
struct Departed {
    session: PlayerSession,
    uuid: Uuid,
    unannounced: Option<String>,
}

#[derive(Component, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct HatShown(bool);

impl PlayerList {
    fn listed(&self, session: PlayerSession) -> bool {
        self.entries.iter().any(|entry| entry.session == session)
    }

    fn everyone(&self) -> Option<PacketTarget> {
        self.everyone_but(None)
    }

    fn everyone_but(&self, skip: Option<PlayerSession>) -> Option<PacketTarget> {
        let sessions: SmallVec<[PlayerSession; 8]> = self
            .entries
            .iter()
            .map(|entry| entry.session)
            .filter(|&session| Some(session) != skip)
            .collect();
        (!sessions.is_empty()).then_some(PacketTarget::PlayerSet(sessions))
    }
}

pub(crate) fn join(
    world: &mut World,
    attached: &[OutboundPlayerAttached],
    game_modes: &[OutboundGameMode],
) {
    if attached.is_empty() || !world.contains_resource::<PlayerList>() {
        return;
    }
    let mut packets = Vec::new();
    world.resource_scope(|world, mut list: Mut<PlayerList>| {
        for joined in attached {
            if list.listed(joined.session) {
                continue;
            }
            let game_mode = game_modes
                .iter()
                .rev()
                .find(|change| change.session == joined.session)
                .map_or(joined.game_mode, |change| change.game_mode);
            let Some(anchor) = world
                .get_resource::<SessionAnchors>()
                .and_then(|anchors| anchors.get(joined.session))
            else {
                continue;
            };
            let (Some(profile), Some(connection)) = (
                world.get::<GameProfile>(anchor).cloned(),
                world
                    .get::<SessionConnection>(anchor)
                    .map(SessionConnection::entity),
            ) else {
                continue;
            };
            let others = list.everyone_but(None);
            list.entries.push(Entry {
                session: joined.session,
                connection,
                profile,
                game_mode,
            });
            let Some(Ok(own)) = list
                .entries
                .last()
                .map(|entry| join_packet(core::slice::from_ref(&listed(world, entry).entry())))
            else {
                continue;
            };
            if let Some(others) = others {
                if let Some(message) = list
                    .entries
                    .last()
                    .and_then(|entry| presence(&entry.profile.username, JOINED))
                {
                    packets.push(to_target(others.clone(), message));
                }
                packets.push(to_target(others, PacketPayload::PlayerInfo(own)));
            }
            let entries: Vec<PlayerListEntry<'_>> = list
                .entries
                .iter()
                .map(|entry| listed(world, entry).entry())
                .collect();
            match join_packet(&entries) {
                Ok(packet) => packets.push(to(joined.session, PacketPayload::PlayerInfo(packet))),
                Err(error) => {
                    tracing::warn!("the player list of a joiner did not encode: {error:#}");
                }
            }
        }
    });
    if !packets.is_empty() {
        packet_delivery::deliver_all(world, packets);
    }
}

pub(crate) fn change_game_modes(world: &mut World, game_modes: &[OutboundGameMode]) {
    let Some(mut list) = world.get_resource_mut::<PlayerList>() else {
        return;
    };
    let mut packets = Vec::new();
    for change in game_modes {
        let Some(entry) = list
            .entries
            .iter_mut()
            .find(|entry| entry.session == change.session)
        else {
            continue;
        };
        if entry.game_mode == change.game_mode {
            continue;
        }
        entry.game_mode = change.game_mode;
        let uuid = entry.profile.id;
        match game_mode_packet(uuid, change.game_mode) {
            Ok(packet) => packets.extend(
                list.everyone()
                    .map(|everyone| to_target(everyone, PacketPayload::PlayerInfo(packet))),
            ),
            Err(error) => tracing::warn!("a game mode update did not encode: {error:#}"),
        }
    }
    if !packets.is_empty() {
        packet_delivery::deliver_all(world, packets);
    }
}

pub(crate) fn remove_departed(world: &mut World) {
    if world
        .get_resource::<PlayerList>()
        .is_none_or(|list| list.departed.is_empty())
    {
        return;
    }
    let departing: SmallVec<[PlayerSession; 8]> = world
        .query::<&Departing>()
        .iter(world)
        .map(|departing| departing.session)
        .collect();
    let gone: SmallVec<[Uuid; 4]> = world
        .get_resource_mut::<PlayerList>()
        .map(|mut list| {
            let mut gone = SmallVec::new();
            list.departed.retain(|departed| {
                let released =
                    departed.unannounced.is_none() && !departing.contains(&departed.session);
                if released {
                    gone.push(departed.uuid);
                }
                !released
            });
            gone
        })
        .unwrap_or_default();
    if gone.is_empty() {
        return;
    }
    muxer_link::deliver_answers(world, Answers::All);
    let Some(everyone) = world
        .get_resource::<PlayerList>()
        .and_then(PlayerList::everyone)
    else {
        return;
    };
    let packets: Vec<OutboundPlayerPacket> = gone
        .into_iter()
        .filter_map(|uuid| match remove_packet(uuid) {
            Ok(packet) => Some(to_target(
                everyone.clone(),
                PacketPayload::PlayerInfo(packet),
            )),
            Err(error) => {
                tracing::warn!("the removal of a list entry did not encode: {error:#}");
                None
            }
        })
        .collect();
    packet_delivery::deliver_all(world, packets);
}

pub(crate) fn announce_departures(world: &mut World) {
    let Some(mut list) = world.get_resource_mut::<PlayerList>() else {
        return;
    };
    if list
        .departed
        .iter()
        .all(|departed| departed.unannounced.is_none())
    {
        return;
    }
    let everyone = list.everyone();
    let mut packets = Vec::new();
    for departed in &mut list.departed {
        let Some(username) = departed.unannounced.take() else {
            continue;
        };
        if let (Some(everyone), Some(message)) = (&everyone, presence(&username, LEFT)) {
            packets.push(to_target(everyone.clone(), message));
        }
    }
    if !packets.is_empty() {
        packet_delivery::deliver_all(world, packets);
    }
}

fn leave(remove: On<Remove<ServerSideConnection>>, mut list: ResMut<PlayerList>) {
    let connection = remove.event().entity;
    let Some(entry) = list
        .entries
        .extract_if(.., |entry| entry.connection == connection)
        .next()
    else {
        return;
    };
    list.departed.push(Departed {
        session: entry.session,
        uuid: entry.profile.id,
        unannounced: Some(entry.profile.username),
    });
}

fn configure_hat(
    on: On<Received<ConfigurationInformation<'static>>>,
    hats: Query<&mut HatShown>,
    commands: Commands,
) {
    if let Some(packet) = on.packet() {
        record_hat(
            on.entity,
            packet.0.displayed_skin_parts.hat(),
            hats,
            commands,
        );
    }
}

fn play_hat(
    on: On<Received<GameInformation<'static>>>,
    hats: Query<&mut HatShown>,
    commands: Commands,
) {
    if let Some(packet) = on.packet() {
        record_hat(
            on.entity,
            packet.0.displayed_skin_parts.hat(),
            hats,
            commands,
        );
    }
}

fn record_hat(
    connection: Entity,
    hat: bool,
    mut hats: Query<&mut HatShown>,
    mut commands: Commands,
) {
    match hats.get_mut(connection) {
        Ok(mut held) => {
            held.set_if_neq(HatShown(hat));
        }
        Err(_) => {
            commands.entity(connection).try_insert(HatShown(hat));
        }
    }
}

fn send_hats(
    hats: Populated<(Entity, &HatShown), Changed<HatShown>>,
    list: Res<PlayerList>,
    mut writer: MessageWriter<OutboundPlayerPacket>,
) {
    for (connection, &HatShown(hat)) in &hats {
        let Some(entry) = list
            .entries
            .iter()
            .find(|entry| entry.connection == connection)
        else {
            continue;
        };
        let Some(everyone) = list.everyone() else {
            return;
        };
        match hat_packet(entry.profile.id, hat) {
            Ok(packet) => {
                writer.write(to_target(everyone, PacketPayload::PlayerInfo(packet)));
            }
            Err(error) => tracing::warn!("a hat update did not encode: {error:#}"),
        }
    }
}

fn latency_due(mut ticks: Local<u32>) -> bool {
    *ticks = ticks.saturating_add(1);
    let due = *ticks >= LATENCY_PERIOD_TICKS;
    if due {
        *ticks = 0;
    }
    due
}

fn send_latency(
    list: Res<PlayerList>,
    latencies: Query<&Latency>,
    mut entries: Local<Vec<PlayerListEntry<'static>>>,
    mut writer: MessageWriter<OutboundPlayerPacket>,
) {
    let Some(everyone) = list.everyone() else {
        return;
    };
    entries.clear();
    entries.extend(list.entries.iter().map(|entry| {
        let latency = latencies
            .get(entry.connection)
            .map_or(0, |latency| latency.0);
        latency_entry(entry.profile.id, latency)
    }));
    match latency_packet(&entries) {
        Ok(packet) => {
            writer.write(to_target(everyone, PacketPayload::PlayerInfo(packet)));
        }
        Err(error) => tracing::warn!("the latency update did not encode: {error:#}"),
    }
}

const JOINED: &str = "multiplayer.player.joined";
const LEFT: &str = "multiplayer.player.left";

fn listed<'a>(world: &World, entry: &'a Entry) -> ListedPlayer<'a> {
    ListedPlayer {
        uuid: entry.profile.id,
        username: &entry.profile.username,
        properties: &entry.profile.properties,
        game_mode: entry.game_mode,
        latency: world
            .get::<Latency>(entry.connection)
            .map_or(0, |latency| latency.0),
        hat: world
            .get::<HatShown>(entry.connection)
            .is_some_and(|hat| hat.0),
    }
}

fn presence(username: &str, key: &'static str) -> Option<PacketPayload> {
    let text: Text =
        Text::translate(key, vec![username.to_owned().into_text()]).color(Color::YELLOW);
    RawText::from_text(&text).ok().map(system_chat)
}
