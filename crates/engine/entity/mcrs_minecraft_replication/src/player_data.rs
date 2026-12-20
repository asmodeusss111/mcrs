use crate::attribute_state::AttributeState;
use crate::mob_signal::MobSignal;
use crate::player_entries::PlayerEntries;
use crate::pose::Pose;
use mcrs_engine_tile_delta::ViewerId;
use mcrs_minecraft_protocol_field::Hand;
use mcrs_minecraft_protocol_field::SwingAnimationKind;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerData {
    Spawn(PlayerSpawn),
    Pose(Pose),
    Attribute(AttributeState),
    Entries(PlayerEntries),
    Swing {
        hand: Hand,
        animation: SwingAnimationKind,
        duration: i32,
        recipients: SwingRecipients,
    },
    Signal(MobSignal),
    Hide,
    Show,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlayerSpawn {
    pub viewer: ViewerId,
    pub uuid: Uuid,
    pub pose: Pose,
    pub attributes: Vec<AttributeState>,
    pub entries: PlayerEntries,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwingRecipients {
    #[default]
    Observers,
    SelfAndObservers,
}
