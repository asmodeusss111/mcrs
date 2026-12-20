use bevy_app::{App, FixedPostUpdate, Plugin, Update};
use bevy_ecs::message::signal_message_update_system;
use bevy_ecs::query::With;
use bevy_ecs::schedule::common_conditions::any_match_filter;
use bevy_ecs::schedule::{IntoScheduleConfigs, Schedule, SingleThreadedExecutor};
use mcrs_minecraft_engine_bus::OutboundPlayerPacket;
use mcrs_minecraft_engine_connection::BridgeTelemetry;
use mcrs_minecraft_engine_connection::ServerSideConnection;
use mcrs_minecraft_engine_shared::{InboundPlayerPacket, OutboundPlayerAttached};

use crate::bridge;
use crate::bridge_queue::OutboundQueue;
use crate::dim_inputs::DimInputsPlugin;
use crate::disconnect::DisconnectProtocolPlugin;

pub struct BridgePlugin;

impl Plugin for BridgePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BridgeTelemetry>();
        app.add_message::<OutboundPlayerPacket>();
        app.add_message::<InboundPlayerPacket>();
        app.add_message::<OutboundPlayerAttached>();
        app.add_observer(bridge::attach_outbound_queue);

        app.init_resource::<bridge::PendingConnections>();
        let mut flush = Schedule::new(bridge::OutboundFlush);
        flush.set_executor(SingleThreadedExecutor::new());
        app.add_schedule(flush);
        app.add_systems(
            bridge::OutboundFlush,
            (
                bridge::bridge_outbound.run_if(bridge::messages_pending::<OutboundPlayerPacket>),
                bridge::dispatch_encode
                    .run_if(any_match_filter::<(With<OutboundQueue>, With<ServerSideConnection>)>),
            )
                .chain(),
        );
        app.add_systems(
            FixedPostUpdate,
            (
                bridge::run_outbound_flush.after(signal_message_update_system),
                bridge::bridge_inbound,
            )
                .chain(),
        );

        app.add_systems(
            Update,
            (
                bridge::bridge_inbound_to_channel
                    .run_if(bridge::messages_pending::<InboundPlayerPacket>),
                bridge::bridge_player_attach
                    .run_if(bridge::messages_pending::<OutboundPlayerAttached>),
                bridge::forward_pending_inbound.run_if(bridge::inbound_held),
            )
                .chain(),
        );

        app.add_plugins(DisconnectProtocolPlugin);
        app.add_plugins(DimInputsPlugin);
    }
}
