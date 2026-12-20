use bevy_app::App;
use bevy_ecs::change_detection::DetectChangesMut;
use bevy_ecs::entity::Entity;
use bevy_time::{TimePlugin, TimeUpdateStrategy};
use mcrs_engine_tile_delta::EntityEvent;
use mcrs_minecraft_engine_entity::Player;
use mcrs_minecraft_engine_player::PlayerTrackerPlugin;
use mcrs_minecraft_engine_player_flow::{OrderedPlayer, PlayerFlowPlugin, PlayerOrder, SwingOrder};
use mcrs_minecraft_engine_player_state::{Effect, PlayerFileState};
use mcrs_minecraft_engine_player_swing::{PlayerSwingPlugin, SwingPlayer};
use mcrs_minecraft_engine_session::{DimPlayerIndex, PlayerSession};
use mcrs_minecraft_engine_shared::{
    InboundPlayerDespawn, InboundPlayerSpawn, Replicated, TileEvents, Visibility,
};
use mcrs_minecraft_engine_tick::BirthClock;
use mcrs_minecraft_entity_key::{EntityId, TileKey};
use mcrs_minecraft_game_mode::{GameMode, PlayerGameMode};
use mcrs_minecraft_protocol_field::Hand;
use mcrs_minecraft_protocol_field::SwingAnimationKind;
use mcrs_minecraft_replication::{PlayerData, ReplicationData, SwingRecipients};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EmittedSwing {
    hand: Hand,
    animation: SwingAnimationKind,
    duration: i32,
    recipients: SwingRecipients,
}

fn test_app() -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((TimePlugin, PlayerSwingPlugin, PlayerTrackerPlugin))
        .add_message::<InboundPlayerDespawn>()
        .insert_resource(TimeUpdateStrategy::FixedTimesteps(1));
    app.update();
    let world = app.world_mut();
    world.insert_resource(BirthClock(10));
    let player = world
        .spawn((
            Player,
            PlayerGameMode(GameMode::Survival),
            PlayerFileState::default(),
            Replicated {
                id: EntityId(99),
                tile: TileKey::new(0, 0, 0),
                visibility: Visibility::Shown,
            },
        ))
        .id();
    (app, player)
}

fn run_and_take_swings(app: &mut App) -> Vec<EmittedSwing> {
    app.update();
    let deltas = app.world_mut().resource_mut::<TileEvents>().take();
    deltas
        .tiles
        .iter()
        .flat_map(|delta| delta.events.iter())
        .filter_map(|event| match &event.event {
            EntityEvent::Data(ReplicationData::Player(PlayerData::Swing {
                hand,
                animation,
                duration,
                recipients,
            })) => Some(EmittedSwing {
                hand: *hand,
                animation: *animation,
                duration: *duration,
                recipients: *recipients,
            }),
            _ => None,
        })
        .collect()
}

#[test]
fn apply_player_swings_dedups_same_tick_and_scales_cooldown_with_unscaled_wire() {
    let (mut app, player) = test_app();
    app.world_mut().write_message(SwingPlayer::new(
        player,
        Hand::Off,
        SwingAnimationKind::Stab,
        10,
    ));
    app.world_mut()
        .write_message(SwingPlayer::default_main(player));
    assert_eq!(
        run_and_take_swings(&mut app),
        vec![EmittedSwing {
            hand: Hand::Off,
            animation: SwingAnimationKind::Stab,
            duration: 10,
            recipients: SwingRecipients::Observers,
        }],
        "SWG-STA-004: at most one swing per player per tick"
    );

    app.world_mut()
        .get_mut::<PlayerFileState>(player)
        .expect("player state")
        .active_effects
        .push(Effect {
            id: "minecraft:mining_fatigue".to_owned(),
            amplifier: 1,
            duration: 40,
            ambient: false,
            show_particles: true,
            show_icon: Some(true),
            hidden_effect: None,
        });
    app.world_mut().insert_resource(BirthClock(15));
    app.world_mut()
        .write_message(SwingPlayer::default_main(player));
    assert!(
        run_and_take_swings(&mut app).is_empty(),
        "SWG-STA-005: D=10 blocks tick T+5"
    );

    app.world_mut().insert_resource(BirthClock(16));
    app.world_mut()
        .write_message(SwingPlayer::default_main(player));
    assert_eq!(
        run_and_take_swings(&mut app),
        vec![EmittedSwing {
            hand: Hand::Main,
            animation: SwingAnimationKind::Whack,
            duration: 6,
            recipients: SwingRecipients::Observers,
        }],
        "SWG-CMP-003: wire duration remains unscaled under mining fatigue"
    );

    app.world_mut().insert_resource(BirthClock(21));
    app.world_mut()
        .write_message(SwingPlayer::default_main(player));
    assert!(
        run_and_take_swings(&mut app).is_empty(),
        "SWG-STA-002/005: mining fatigue 1 expands B=6 to D=10 blocking T+5"
    );

    app.world_mut().insert_resource(BirthClock(22));
    app.world_mut()
        .write_message(SwingPlayer::default_main(player));
    assert_eq!(
        run_and_take_swings(&mut app),
        vec![EmittedSwing {
            hand: Hand::Main,
            animation: SwingAnimationKind::Whack,
            duration: 6,
            recipients: SwingRecipients::Observers,
        }],
        "SWG-STA-002/005: D=10 unlocks at T+6"
    );
}

#[test]
fn player_order_swing_wires_into_player_swing_pipeline_and_shares_cooldown() {
    let (mut app, player) = test_app();
    app.add_plugins(PlayerFlowPlugin)
        .add_message::<InboundPlayerSpawn>();
    let non_player = app.world_mut().spawn_empty().id();
    let player_session = PlayerSession(1);
    let non_player_session = PlayerSession(2);
    {
        let mut index = app.world_mut().resource_mut::<DimPlayerIndex>();
        index.0.insert(player_session, player);
        index.0.insert(non_player_session, non_player);
    }

    app.world_mut().write_message(OrderedPlayer {
        session: non_player_session,
        order: PlayerOrder::Swing(SwingOrder::new(Hand::Main, SwingAnimationKind::Whack, 6)),
    });
    assert!(
        run_and_take_swings(&mut app).is_empty(),
        "a swing order for a non-player publishes nothing"
    );

    app.world_mut()
        .get_mut::<PlayerGameMode>(player)
        .expect("player mode")
        .set_if_neq(PlayerGameMode(GameMode::Spectator));
    app.world_mut().write_message(OrderedPlayer {
        session: player_session,
        order: PlayerOrder::Swing(SwingOrder::new(Hand::Off, SwingAnimationKind::Stab, 8)),
    });
    assert_eq!(
        run_and_take_swings(&mut app),
        vec![EmittedSwing {
            hand: Hand::Off,
            animation: SwingAnimationKind::Stab,
            duration: 8,
            recipients: SwingRecipients::SelfAndObservers,
        }],
        "CMD-SWG-006: PlayerOrder::Swing publishes self-included swing for spectators"
    );

    app.world_mut().insert_resource(BirthClock(14));
    app.world_mut().write_message(SwingPlayer::command(
        player,
        Hand::Main,
        SwingAnimationKind::Whack,
        6,
    ));
    assert!(
        run_and_take_swings(&mut app).is_empty(),
        "CMD-SWG-006: D=8 blocks T+4 across swing sources"
    );
}
