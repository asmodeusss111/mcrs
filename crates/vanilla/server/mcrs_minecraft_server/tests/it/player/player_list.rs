use bevy_ecs::entity::Entity;
use mcrs_minecraft_engine_bridge::{DisconnectProtocolPlugin, SessionConnection};
use mcrs_minecraft_engine_bus::{OutboundPlayerPacket, PacketPayload};
use mcrs_minecraft_engine_connection::ServerSideConnection;
use mcrs_minecraft_engine_session::PlayerSession;
use mcrs_minecraft_network::join::client_information;
use mcrs_minecraft_protocol::client_information::{ClientInformation, DisplayedSkinParts};
use mcrs_minecraft_protocol::uuid::Uuid;
use mcrs_minecraft_protocol::{Decode, Packet};
use mcrs_minecraft_protocol_clientbound::clientbound::{
    ClientboundAddEntity, ClientboundPlayerInfoRemove, ClientboundPlayerInfoUpdate,
    ClientboundRemoveEntities,
};
use mcrs_minecraft_protocol_serverbound::serverbound::ServerboundClientInformation;
use mcrs_minecraft_text::{Color, IntoText, Text};

use crate::host_app::{self, PlayServer, sent_to};
use crate::mock_connection;

const FAR: Uuid = Uuid::from_u128(1);
const NEAR: Uuid = Uuid::from_u128(2);
const JOINER: Uuid = Uuid::from_u128(3);

#[derive(Debug, PartialEq)]
enum Seen {
    Message(Text),
    Entries {
        every_action: bool,
        uuids: Vec<Uuid>,
    },
    Hat(Uuid, bool),
    Removed(Vec<Uuid>),
    Added(Uuid),
    EntitiesRemoved,
}

fn seen(packets: Vec<PacketPayload>) -> Vec<Seen> {
    let mut out = Vec::new();
    for packet in packets {
        match &packet {
            PacketPayload::SystemChat(chat) => {
                out.push(Seen::Message(chat.content.to_text().unwrap()));
            }
            PacketPayload::PlayerInfo(_) => {
                for (id, body) in host_app::player_info(std::slice::from_ref(&packet)) {
                    out.push(list_packet(id, &body));
                }
            }
            PacketPayload::Replication(_) => {
                for (id, body) in host_app::replicated(std::slice::from_ref(&packet)) {
                    if id == ClientboundAddEntity::ID {
                        let add = ClientboundAddEntity::decode(&mut body.as_slice()).unwrap();
                        out.push(Seen::Added(add.uuid));
                    } else if id == ClientboundRemoveEntities::ID {
                        out.push(Seen::EntitiesRemoved);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn list_packet(id: i32, body: &[u8]) -> Seen {
    if id == ClientboundPlayerInfoRemove::ID {
        let remove = ClientboundPlayerInfoRemove::decode(&mut &body[..]).unwrap();
        return Seen::Removed(remove.players);
    }
    assert_eq!(id, ClientboundPlayerInfoUpdate::ID);
    let update = ClientboundPlayerInfoUpdate::decode(&mut &body[..]).unwrap();
    if update.actions.into_bits() == 1 << 7 {
        let entry = &update.entries[0];
        return Seen::Hat(entry.player_uuid, entry.show_hat);
    }
    let every_action = update.actions.into_bits() == u8::MAX;
    assert!(
        update.entries.iter().all(|entry| entry.listed
            && entry.list_order == 0
            && entry.display_name.is_none()
            && entry.chat_data.is_none()),
        "PLIST-ENT-001: listed, order 0, no display name and no chat session"
    );
    let mut uuids: Vec<Uuid> = update
        .entries
        .iter()
        .map(|entry| entry.player_uuid)
        .collect();
    uuids.sort();
    Seen::Entries {
        every_action,
        uuids,
    }
}

fn message(key: &'static str, name: &str) -> Seen {
    Seen::Message(Text::translate(key, vec![name.to_owned().into_text()]).color(Color::YELLOW))
}

fn entries(uuids: &[Uuid]) -> Seen {
    Seen::Entries {
        every_action: true,
        uuids: uuids.to_vec(),
    }
}

struct Lobby {
    server: PlayServer,
    far: Entity,
    near: Entity,
}

impl Lobby {
    fn start() -> Self {
        let mut app = host_app::make_host_app();
        app.add_plugins(DisconnectProtocolPlugin);
        let mut server = PlayServer::start_in(
            app,
            &[
                ("minecraft:overworld", "minecraft:overworld"),
                ("minecraft:the_end", "minecraft:the_end"),
            ],
            &[],
            0,
        );
        let end = host_app::label_of(&server.app, "minecraft:the_end");
        let far = server.admit(end, FAR, "Far");
        server.ticks_all(3);
        let overworld = server.dim;
        let near = server.admit(overworld, NEAR, "Near");
        server.ticks_all(3);
        Self { server, far, near }
    }

    fn session(&self, anchor: Entity) -> PlayerSession {
        self.server.session_of(anchor).unwrap()
    }

    fn join(&mut self) -> (Entity, Vec<OutboundPlayerPacket>) {
        let overworld = self.server.dim;
        let joiner = self.server.admit(overworld, JOINER, "Joiner");
        (joiner, self.server.ticks_all(3))
    }

    fn disconnect(&mut self, anchor: Entity) -> Vec<OutboundPlayerPacket> {
        let world = self.server.app.world_mut();
        let connection = world.get::<SessionConnection>(anchor).unwrap().entity();
        let (raw, _frames) = mock_connection::make_mock_raw_connection();
        world
            .entity_mut(connection)
            .insert(ServerSideConnection { raw: Box::new(raw) })
            .remove::<ServerSideConnection>();
        self.server.ticks_all(5)
    }
}

#[test]
fn a_join_reaches_every_dimension_and_each_entry_comes_before_its_spawn() {
    let mut lobby = Lobby::start();
    let (far, near) = (lobby.session(lobby.far), lobby.session(lobby.near));
    let (joiner, packets) = lobby.join();
    let joiner = lobby.session(joiner);
    let joined = message("multiplayer.player.joined", "Joiner");
    let cases = [
        (
            "PLIST-SCP-001, PLIST-JOIN-001: a receiver in another dimension",
            far,
            vec![joined, entries(&[JOINER])],
        ),
        (
            "PLIST-JOIN-001: a receiver in range gets the entry before the spawn",
            near,
            vec![
                message("multiplayer.player.joined", "Joiner"),
                entries(&[JOINER]),
                Seen::Added(JOINER),
            ],
        ),
        (
            "PLIST-JOIN-002: the joiner gets every entry, its own included, before any spawn",
            joiner,
            vec![entries(&[FAR, NEAR, JOINER]), Seen::Added(NEAR)],
        ),
    ];
    for (rule, session, expected) in cases {
        assert_eq!(seen(sent_to(session, packets.clone())), expected, "{rule}");
    }
}

#[test]
fn a_departure_reaches_every_dimension_and_removes_the_entity_before_the_entry() {
    let mut lobby = Lobby::start();
    let (joiner, _) = lobby.join();
    let (far, near) = (lobby.session(lobby.far), lobby.session(lobby.near));
    let packets = lobby.disconnect(joiner);
    let left = || message("multiplayer.player.left", "Joiner");
    let cases = [
        (
            "PLIST-DEP-001: a receiver in another dimension gets no remove_entities",
            far,
            vec![left(), Seen::Removed(vec![JOINER])],
        ),
        (
            "PLIST-DEP-001: remove_entities comes before player_info_remove",
            near,
            vec![left(), Seen::EntitiesRemoved, Seen::Removed(vec![JOINER])],
        ),
    ];
    for (rule, session, expected) in cases {
        assert_eq!(seen(sent_to(session, packets.clone())), expected, "{rule}");
    }
}

#[test]
fn only_a_change_of_the_hat_bit_sends_a_hat_update_to_every_player() {
    let mut lobby = Lobby::start();
    let far = lobby.session(lobby.far);
    let information = |parts: DisplayedSkinParts| {
        ServerboundClientInformation(ClientInformation {
            displayed_skin_parts: parts,
            ..client_information(2)
        })
    };
    let mut hats = Vec::new();
    for parts in [
        DisplayedSkinParts::new().with_hat(true),
        DisplayedSkinParts::new().with_hat(true).with_cape(true),
        DisplayedSkinParts::new(),
    ] {
        lobby.server.queue(lobby.near, &information(parts));
        hats.extend(seen(sent_to(far, lobby.server.ticks_all(1))));
    }
    assert_eq!(
        hats,
        [Seen::Hat(NEAR, true), Seen::Hat(NEAR, false)],
        "PLIST-UPD-002"
    );
}
