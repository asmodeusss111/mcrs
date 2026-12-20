use crate::persisted_registry::PersistedSnapshot;
use bevy_ecs::message::Message;
use bytes::Bytes;
use mcrs_minecraft_engine_packet_events::Trigger;
use mcrs_minecraft_engine_session::PlayerSession;
use mcrs_minecraft_game_mode::GameMode;
use mcrs_minecraft_network::Instant;
use mcrs_minecraft_resource::ResourceKeyBuf;
use std::sync::Arc;

#[derive(Message, Clone, Debug)]
pub struct InboundPlayerPacket {
    pub session: PlayerSession,
    pub id: i32,
    pub data: Bytes,
    pub trigger: Option<Trigger>,
    pub acknowledged_tick: u64,
    pub arrival: Instant,
}

#[derive(Message, Clone, Debug)]
pub struct InboundPlayerSpawn {
    pub session: PlayerSession,
    pub snapshot: PersistedSnapshot,
    pub dimensions: Arc<[ResourceKeyBuf<mcrs_minecraft_dimension_key::registry_keys::Dimension>]>,
}

#[derive(Message, Clone, Debug)]
pub struct OutboundPlayerAttached {
    pub session: PlayerSession,
    pub game_mode: GameMode,
}

#[derive(Message, Clone, Copy, Debug)]
pub struct OutboundGameMode {
    pub session: PlayerSession,
    pub game_mode: GameMode,
}

#[derive(Message, Clone, Debug)]
pub struct InboundPlayerDespawn {
    pub session: PlayerSession,
}

#[derive(Message, Clone, Debug)]
pub struct OutboundPlayerReleased {
    pub session: PlayerSession,
}
