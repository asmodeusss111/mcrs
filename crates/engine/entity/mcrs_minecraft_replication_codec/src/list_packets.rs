use bytes::{BufMut, Bytes, BytesMut};
use mcrs_minecraft_game_mode::GameMode;
use mcrs_minecraft_profile::Property;
use mcrs_minecraft_protocol::{Encode, Packet, Result};
use mcrs_minecraft_protocol_clientbound::clientbound::{
    ClientboundPlayerInfoRemove, ClientboundPlayerInfoUpdate,
};
use mcrs_minecraft_protocol_clientbound::player_list::{PlayerListActions, PlayerListEntry};
use std::borrow::Cow;
use uuid::Uuid;

#[derive(Clone, Copy, Debug)]
pub struct ListedPlayer<'a> {
    pub uuid: Uuid,
    pub username: &'a str,
    pub properties: &'a [Property],
    pub game_mode: GameMode,
    pub latency: i32,
    pub hat: bool,
}

impl<'a> ListedPlayer<'a> {
    #[must_use]
    pub fn entry(self) -> PlayerListEntry<'a> {
        PlayerListEntry {
            player_uuid: self.uuid,
            username: self.username,
            properties: Cow::Borrowed(self.properties),
            chat_data: None,
            listed: true,
            ping: self.latency,
            game_mode: self.game_mode,
            display_name: None,
            list_order: 0,
            show_hat: self.hat,
        }
    }
}

#[must_use]
pub fn latency_entry(uuid: Uuid, latency: i32) -> PlayerListEntry<'static> {
    PlayerListEntry {
        player_uuid: uuid,
        ping: latency,
        ..Default::default()
    }
}

pub fn join_packet(entries: &[PlayerListEntry<'_>]) -> Result<Bytes> {
    encode(&ClientboundPlayerInfoUpdate {
        actions: PlayerListActions::from_bits(u8::MAX),
        entries: Cow::Borrowed(entries),
    })
}

pub fn game_mode_packet(uuid: Uuid, game_mode: GameMode) -> Result<Bytes> {
    encode(&ClientboundPlayerInfoUpdate {
        actions: PlayerListActions::new().with_update_game_mode(true),
        entries: Cow::Borrowed(&[PlayerListEntry {
            player_uuid: uuid,
            game_mode,
            ..Default::default()
        }]),
    })
}

pub fn hat_packet(uuid: Uuid, hat: bool) -> Result<Bytes> {
    encode(&ClientboundPlayerInfoUpdate {
        actions: PlayerListActions::new().with_update_hat(true),
        entries: Cow::Borrowed(&[PlayerListEntry {
            player_uuid: uuid,
            show_hat: hat,
            ..Default::default()
        }]),
    })
}

pub fn latency_packet(entries: &[PlayerListEntry<'_>]) -> Result<Bytes> {
    encode(&ClientboundPlayerInfoUpdate {
        actions: PlayerListActions::new().with_update_latency(true),
        entries: Cow::Borrowed(entries),
    })
}

pub fn remove_packet(uuid: Uuid) -> Result<Bytes> {
    encode(&ClientboundPlayerInfoRemove {
        players: vec![uuid],
    })
}

fn encode<P: Packet + Encode>(packet: &P) -> Result<Bytes> {
    let mut bytes = BytesMut::new().writer();
    packet.encode_with_id(&mut bytes)?;
    Ok(bytes.into_inner().freeze())
}
