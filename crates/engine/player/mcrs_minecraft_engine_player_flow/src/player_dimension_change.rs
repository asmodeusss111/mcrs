use crate::MinecraftEntity;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::prelude::With;
use bevy_ecs::world::{EntityRef, World};
use mcrs_minecraft_dimension_key::registry_keys::Dimension as DimensionKey;
use mcrs_minecraft_engine_dimension::{Dimension, InDimension};
use mcrs_minecraft_engine_entity::{ChangeDimensionRequest, Player, Transform};
use mcrs_minecraft_engine_session::{Owner, PlayerSession, SentChunkView};
use mcrs_minecraft_resource::ResourceKeyBuf;

use crate::departure::{CarriedPlayer, Departure, PlayerTransfer};
use crate::dimension_change::{Arrival, DimensionChangeError};
use crate::minecraft_entity::EntityBundle;
use crate::persistence::{HandedPlayerWrite, PlayerSaveQueue};
use crate::player_order::{DepartureRequest, DepartureRequests};
use mcrs_minecraft_engine_shared::{CaptureCause, GameProfile, OpLevelAnnounced};

pub fn depart_players(world: &mut World, departures: &mut Vec<Departure>) {
    let ordered = world
        .get_resource_mut::<DepartureRequests>()
        .map(|mut requests| requests.take())
        .unwrap_or_default();
    let requests: Vec<ChangeDimensionRequest> = world
        .get_resource_mut::<Messages<ChangeDimensionRequest>>()
        .map(|mut written| written.drain().collect())
        .unwrap_or_default();
    if requests.is_empty() && ordered.is_empty() {
        return;
    }
    let written: Vec<DepartureRequest> = requests
        .into_iter()
        .filter_map(|request| {
            if is_own_dimension(world, &request.to) {
                tracing::error!(to = %request.to, "a dimension change names its own dimension");
                return None;
            }
            Some(DepartureRequest {
                player: request.player,
                to: request.to,
                arrival: Arrival::absolute(request.transform),
            })
        })
        .collect();
    for DepartureRequest {
        player,
        to,
        arrival,
    } in written.into_iter().chain(ordered)
    {
        match depart(world, player, to, arrival) {
            Ok(departure) => departures.push(departure),
            Err(error) => {
                tracing::error!(?player, "a player did not change dimension: {error}");
            }
        }
    }
}

pub fn check_departure(player: EntityRef<'_>) -> Result<PlayerSession, DimensionChangeError> {
    let Some(&Owner(session)) = player.get::<Owner>() else {
        return Err(DimensionChangeError::NoPlayer);
    };
    CarriedPlayer::check(player)?;
    Ok(session)
}

#[must_use]
pub fn is_own_dimension(world: &World, to: &ResourceKeyBuf<DimensionKey>) -> bool {
    world
        .try_query_filtered::<&ResourceKeyBuf<DimensionKey>, With<Dimension>>()
        .and_then(|mut own| own.single(world).ok().map(|own| own == to))
        .unwrap_or(false)
}

fn depart(
    world: &mut World,
    player: Entity,
    to: ResourceKeyBuf<DimensionKey>,
    arrival: Arrival,
) -> Result<Departure, DimensionChangeError> {
    let mut leaving = world
        .get_entity_mut(player)
        .map_err(|_| DimensionChangeError::NoPlayer)?;
    let session = check_departure(leaving.as_readonly())?;
    let file = leaving.get::<GameProfile>().map(|profile| profile.id);
    let carried = CarriedPlayer::take(&mut leaving, CaptureCause::DimensionChange)?;
    world.despawn(player);
    let write = file
        .zip(world.get_resource_mut::<PlayerSaveQueue>())
        .map(|(uuid, mut queue)| queue.hand_over(uuid));
    Ok(Departure {
        session,
        to,
        arrival,
        carried,
        write,
    })
}

#[cfg_attr(
    mcrs_lint,
    expect(
        mcrs::exclusive_system,
        reason = "places an arriving player with all its carried components, which needs the whole world"
    )
)]
pub(crate) fn receive_transfers(world: &mut World) {
    let Some(mut messages) = world.get_resource_mut::<Messages<PlayerTransfer>>() else {
        return;
    };
    let transfers: Vec<PlayerTransfer> = messages.drain().collect();
    for transfer in transfers {
        match transfer {
            PlayerTransfer::Arrive(departure) => {
                if let Err(error) = arrive(world, departure) {
                    tracing::error!("a player did not arrive: {error}");
                }
            }
            PlayerTransfer::Return(departure) => {
                let Departure {
                    session,
                    carried,
                    write,
                    ..
                } = departure;
                let transform = carried.transform();
                match place(world, session, transform, carried, SentChunkView::default()) {
                    Ok(_) => take_over_write(world, write),
                    Err(error) => tracing::error!("a player did not return: {error}"),
                }
            }
        }
    }
}

fn take_over_write(world: &mut World, write: Option<HandedPlayerWrite>) {
    if let Some(write) = write {
        world
            .get_resource_or_init::<PlayerSaveQueue>()
            .take_over(write);
    }
}

fn arrive(world: &mut World, departure: Departure) -> Result<Entity, DimensionChangeError> {
    let Departure {
        session,
        arrival,
        carried,
        write,
        ..
    } = departure;
    let level = carried.op_level();
    let arrived = place(
        world,
        session,
        arrival.transform,
        carried,
        SentChunkView::default(),
    )?;
    take_over_write(world, write);
    world.write_message(OpLevelAnnounced {
        player: arrived,
        session,
        level,
    });
    Ok(arrived)
}

pub(crate) fn place(
    world: &mut World,
    session: PlayerSession,
    transform: Transform,
    carried: CarriedPlayer,
    view: SentChunkView,
) -> Result<Entity, DimensionChangeError> {
    let dimension = own_dimension(world)?;
    let player = world
        .spawn((
            EntityBundle {
                minecraft_entity: MinecraftEntity,
                dimension: InDimension(dimension),
                transform,
                uuid: carried.uuid(),
            },
            Owner(session),
            Player,
            view,
        ))
        .id();
    carried.insert_into(world, player);
    Ok(player)
}

pub(crate) fn own_dimension(world: &mut World) -> Result<Entity, DimensionChangeError> {
    world
        .query_filtered::<Entity, With<Dimension>>()
        .single(world)
        .map_err(|_| DimensionChangeError::NoDimension)
}
