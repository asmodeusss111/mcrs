use bevy::prelude::*;
use mcrs_minecraft_entity_animation::PropertyDeclarations;
use mcrs_minecraft_entity_visual::ClientEntityTick;
use mcrs_minecraft_entity_visual_frame::EntityLightSystems;
use mcrs_minecraft_server_ticking::{WorldTicks, WorldTicksPlugin};

use crate::figure_view::FigureView;
use crate::main_world::{
    EntityClock, EntityVm, add_animation, advance_clock, assign_slots, forget_layers_revision,
    frame_clock, release_slot, write_inputs, write_layers, write_ticks,
};
use crate::player_skin::{SkinSlots, assign_skins, release_skin};
use crate::slot_upload::{EntitySlotSystems, SlotArena};

#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct EntityPasses(pub bool);

pub fn entity_passes(passes: Option<Res<EntityPasses>>) -> bool {
    passes.is_some_and(|passes| passes.0)
}

pub struct EntityViewPlugin;

impl Plugin for EntityViewPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<WorldTicksPlugin>() {
            app.add_plugins(WorldTicksPlugin);
        }
        app.init_resource::<SlotArena>()
            .init_resource::<EntityClock>()
            .init_resource::<EntityVm>()
            .init_resource::<SkinSlots>()
            .init_resource::<FigureView>()
            .init_resource::<PropertyDeclarations>()
            .add_systems(
                FixedUpdate,
                advance_clock.before(ClientEntityTick).in_set(WorldTicks),
            )
            .add_systems(
                PostUpdate,
                (
                    frame_clock,
                    assign_slots,
                    assign_skins,
                    write_ticks,
                    write_layers,
                    write_inputs,
                )
                    .chain()
                    .in_set(EntitySlotSystems),
            )
            .configure_sets(
                PostUpdate,
                EntitySlotSystems
                    .after(EntityLightSystems)
                    .run_if(entity_passes),
            )
            .add_observer(add_animation)
            .add_observer(release_slot)
            .add_observer(forget_layers_revision)
            .add_observer(release_skin);
    }
}
