#![cfg(test)]
#![recursion_limit = "256"]
#![expect(clippy::unreachable, reason = "a test reports a failure by panicking")]
#![expect(
    clippy::disallowed_macros,
    clippy::disallowed_types,
    reason = "test input is written as JSON"
)]

mod access {
    mod ban;
    mod op_level;
    mod probe_bans;
    mod whitelist;
}
mod block {
    mod anvil_block_states;
    mod block_break;
    mod block_entities;
    mod block_loot_addressing;
    mod block_place;
    mod block_support;
    mod falling_block;
    mod pick_block;
}
mod bridge {
    mod bridge_dispatch;
    mod bridge_inbound;
    mod bridge_outbound;
    mod bus_e2e;
    mod channel_overload;
}
mod command {
    mod attribute_command;
    pub(crate) mod chat;
    mod command_effects;
    pub(crate) mod commands;
    mod environment_attribute_command;
    mod hostile_commands;
    mod teleport_commands;
    mod time_commands;
}
mod connection {
    pub(crate) mod client_join;
    pub(crate) mod configuration_registries;
    mod configuration_start;
    mod configuration_tags;
    mod cross_player_isolation;
    mod disconnect;
    mod epoch_round_trip;
    mod login_handshake_e2e;
    mod login_profile;
    mod play_state_delivery;
    pub(crate) mod proxy_forwarding;
    mod session_lifecycle;
    mod teleport_confirmation;
}
mod dimension {
    mod dimension_change;
    mod dimension_list;
    mod dimension_plugins;
    mod dimension_type;
}
mod mob {
    mod dead_targets;
    mod entity_ids;
    mod entity_replication;
    mod item_summon;
    mod mob_ai;
    pub(crate) mod mob_replication;
}
mod player {
    mod death_drops;
    mod death_messages;
    mod inventory;
    mod own_attributes;
    mod player_attack;
    mod player_list;
    mod player_pose;
    mod respawn;
    mod sprint_attribute;
    mod swing;
}
mod runtime {
    mod game_pause;
    mod host_subapp_handoff;
    mod run_server_loop_exit;
    mod schedule_ambiguity;
    mod subapp_lifecycle;
    mod thread_budget;
    mod tick_determinism;
    mod tick_freeze;
}
mod world {
    mod column_store;
    mod dimension_respawn;
    mod light_engine_e2e;
    pub(crate) mod persistence;
    mod player_file;
    mod structure_assets;
    mod view_distance;
    pub(crate) mod world_server;
    mod worldgen_y_range_clamp;
}
mod host_app;
#[path = "common/mock_connection.rs"]
mod mock_connection;
mod support;
