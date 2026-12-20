use bevy_app::{App, First, Plugin, Update};
use bevy_ecs::message::MessageUpdateSystems;
use bevy_ecs::prelude::*;
use mcrs_minecraft_engine_dimension::GameRules;
use mcrs_minecraft_engine_tick::{TickPace, TickState};

use mcrs_minecraft_engine_bus::{OutboundPlayerPacket, PacketTarget, to_target};
use mcrs_minecraft_engine_shared::{ServerEdit, Weather};

use crate::host_notice_systems::HostNoticeSystems;

pub struct ServerStateHostPlugin;

impl Plugin for ServerStateHostPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameRules>();
        app.init_resource::<Weather>();
        app.add_systems(
            First,
            project_tick_state
                .run_if(resource_exists::<TickPace>)
                .after(MessageUpdateSystems),
        );
        app.add_observer(apply_host_edit);
        app.configure_sets(
            Update,
            (
                HostNoticeSystems::PlayerList,
                HostNoticeSystems::Reports,
                HostNoticeSystems::TickState,
            )
                .chain(),
        );
        app.add_systems(
            Update,
            announce_tick_state
                .run_if(resource_exists::<TickPace>)
                .in_set(HostNoticeSystems::TickState),
        );
    }
}

fn project_tick_state(
    pace: Res<TickPace>,
    state: Option<ResMut<TickState>>,
    mut commands: Commands,
) {
    match state {
        Some(mut state) => {
            state.set_if_neq(pace.state());
        }
        None => commands.insert_resource(pace.state()),
    }
}

fn announce_tick_state(
    mut pace: ResMut<TickPace>,
    mut packets: MessageWriter<OutboundPlayerPacket>,
) {
    if pace.bypass_change_detection().take_state_change() {
        packets.write(to_target(
            PacketTarget::AllPlayers,
            mcrs_minecraft_engine_shared::ticking_state(pace.state()),
        ));
    }
    if let Some(steps) = pace.bypass_change_detection().take_steps_change() {
        packets.write(to_target(
            PacketTarget::AllPlayers,
            mcrs_minecraft_engine_shared::ticking_step(steps),
        ));
    }
}

pub(crate) fn apply_host_edit(edit: On<ServerEdit>, mut commands: Commands) {
    let edit = *edit.event();
    commands.queue(move |world: &mut World| mcrs_minecraft_engine_shared::apply_edit(world, edit));
}
