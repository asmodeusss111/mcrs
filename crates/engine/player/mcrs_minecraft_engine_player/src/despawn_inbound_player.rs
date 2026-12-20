use bevy_ecs::message::MessageReader;
use bevy_ecs::prelude::{Commands, Query, Res, With};
use bevy_ecs::world::World;
use mcrs_minecraft_engine_entity::Player;
use mcrs_minecraft_engine_player_flow::queue_player_save;
use mcrs_minecraft_engine_session::DimPlayerIndex;
use mcrs_minecraft_engine_shared::{CaptureCause, InboundPlayerDespawn, OutboundPlayerReleased};

pub fn despawn_inbound_player(
    mut reader: MessageReader<InboundPlayerDespawn>,
    index: Res<DimPlayerIndex>,
    players: Query<(), With<Player>>,
    mut commands: Commands,
) {
    for msg in reader.read() {
        if let Some(&entity) = index.0.get(&msg.session)
            && players.contains(entity)
        {
            let session = msg.session;
            commands.queue(move |world: &mut World| {
                queue_player_save(world, entity, Some(session), CaptureCause::Leave);
                world.despawn(entity);
            });
        } else {
            let session = msg.session;
            commands.queue(move |world: &mut World| {
                world.write_message(OutboundPlayerReleased { session });
            });
        }
    }
}
