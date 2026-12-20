use bevy_ecs::entity::Entity;
use bevy_ecs::prelude::{In, ResMut, Resource, With};
use bevy_math::{BVec3, DVec3};
use mcrs_command::Limits;
use mcrs_command_graph::{ArgumentHandle, BuildError, NodeId};
use mcrs_command_reader::IntegerArgument;
use mcrs_command_syntax::{ErrorKind, LibraryError};
use mcrs_minecraft_command::{CommandLevel, PermissionCheck};
use mcrs_minecraft_command_context::{CommandResult, CommandTargets};
use mcrs_minecraft_command_effects::{
    AppCommandsExt, Call, CommandOutput, CommandRegistrar, EffectQueue, Feedback, Worlds,
};
use mcrs_minecraft_command_engine::{CommandEvent, CommandLimits, CommandPlugin};
use mcrs_minecraft_command_tree::CommandNodeKind;
use mcrs_minecraft_core::LookAnchor;
use mcrs_minecraft_engine_bus::{PacketPayload, PacketTarget};
use mcrs_minecraft_engine_entity::Transform;
use mcrs_minecraft_engine_session::PlayerSession;
use mcrs_minecraft_engine_shared::Weather;
use mcrs_minecraft_game_mode::GameMode;
use mcrs_minecraft_item::{ItemHoverMap, Text};
use mcrs_minecraft_lang::Language;
use mcrs_minecraft_player_motion_state::RelativeRotation;
use mcrs_minecraft_protocol::uuid::Uuid;
use mcrs_minecraft_protocol::{Bounded, VarInt};
use mcrs_minecraft_protocol_serverbound::serverbound::{
    ServerboundChatCommand, ServerboundCommandSuggestion,
};
use mcrs_minecraft_registries::Named;
use mcrs_minecraft_server::VanillaBlocksPlugin;
use mcrs_minecraft_server::VanillaChatPlugin;
use mcrs_minecraft_vanilla_access::AccessCommandsPlugin;
use mcrs_minecraft_vanilla_command::{Teleport, TeleportPlayer, VanillaCommandsPlugin};
use mcrs_minecraft_vanilla_command_set::{VanillaCommands, VanillaContext};
use mcrs_minecraft_vanilla_server_state::ServerStateCommandsPlugin;
use mcrs_minecraft_vanilla_worldgen_noise::LocateCommandPlugin;

use mcrs_minecraft_block_entity::GeneratedBlockEntity;
use mcrs_minecraft_engine_host::WorldClockHostPlugin;
use mcrs_minecraft_engine_registries::{WorldClockPlugin, install_item_table};
use mcrs_minecraft_engine_section::BlockEntity;
use mcrs_minecraft_environment::AdvanceTime;
use mcrs_minecraft_nbt::nbt_tag::NbtTag;
use mcrs_minecraft_protocol::{Decode, Packet};
use mcrs_minecraft_protocol_clientbound::clientbound::{
    ClientboundCommands, ClientboundPlayerInfoRemove, ClientboundPlayerInfoUpdate,
};
use mcrs_minecraft_registry_fixtures::test_item_table;
use mcrs_minecraft_text::{IntoText, TextContent, TranslateArg};

use crate::host_app::{self, PlayServer};
use crate::support::chats;

#[derive(Clone, Copy)]
struct Echo {
    times: ArgumentHandle<IntegerArgument>,
}

fn echo_at(
    name: &'static str,
) -> impl FnOnce(&mut CommandRegistrar<'_, VanillaCommands, ()>) -> Result<Echo, BuildError> {
    move |r| {
        let echo = r
            .literal(NodeId::ROOT, name)
            .requires(PermissionCheck::Require(CommandLevel::Gamemasters))
            .id()?;
        let times = r
            .arg(
                echo,
                "times",
                IntegerArgument {
                    min: 1,
                    ..IntegerArgument::ANY
                },
            )
            .runs(())
            .id()?;
        Ok(Echo { times })
    }
}

fn run_echo(
    In(call): In<Call<(), Echo>>,
    context: VanillaContext,
    mut feedback: CommandOutput,
) -> CommandResult {
    let command = call.command;
    let times = context.arg(&call.invocation, command.times)?;
    feedback.success(
        &call.invocation,
        format!("echo {times}").into_text(),
        Feedback::Source,
    );
    Ok(times)
}

pub(crate) const OPERATOR: Uuid = Uuid::from_u128(1);
pub(crate) const GUEST: Uuid = Uuid::from_u128(2);

pub(crate) fn start() -> PlayServer {
    with_limits(Limits::default())
}

fn with_limits(limits: Limits) -> PlayServer {
    start_in(&[("minecraft:overworld", "minecraft:overworld")], limits)
}

pub(crate) fn start_in(dimensions: &[(&str, &str)], limits: Limits) -> PlayServer {
    PlayServer::start_in(command_host(limits), dimensions, &[(OPERATOR, 2)], 0)
}

fn command_host(limits: Limits) -> bevy_app::App {
    let mut app = host_app::make_host_app();
    app.insert_resource(CommandLimits(limits));
    app.add_plugins(WorldClockPlugin);
    app.insert_resource(AdvanceTime(false));
    app.add_plugins(WorldClockHostPlugin);
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaChatPlugin);
    app.add_plugins(VanillaCommandsPlugin);
    app.add_plugins(ServerStateCommandsPlugin);
    app.add_plugins(LocateCommandPlugin);
    app.add_command(echo_at("echo"), run_echo).unwrap();
    app.add_command(echo_at("shout"), run_echo).unwrap();
    app
}

pub(crate) fn command(server: &mut PlayServer, anchor: Entity, line: &str) -> Vec<PacketPayload> {
    server.send(
        anchor,
        &ServerboundChatCommand {
            command: Bounded(line),
        },
    )
}

pub(crate) fn suggest(server: &mut PlayServer, anchor: Entity, text: &str) -> Vec<String> {
    let packets = server.send(
        anchor,
        &ServerboundCommandSuggestion {
            id: VarInt(3),
            text: Bounded(text),
        },
    );
    let mut replies = replies(&packets);
    replies.pop().expect("every request gets a reply").1
}

pub(crate) fn transform(server: &mut PlayServer, anchor: Entity) -> Transform {
    let dim = server.dim;
    transform_in(server, dim, anchor)
}

pub(crate) fn transform_in(server: &mut PlayServer, dim: Entity, anchor: Entity) -> Transform {
    let player = server.player_in(dim, anchor).unwrap();
    *server.world_in(dim).get::<Transform>(player).unwrap()
}

pub(crate) fn load_stone_column(server: &mut PlayServer) {
    load_stone_column_at(server, 0, 0);
}

pub(crate) fn load_stone_column_at(server: &mut PlayServer, column_x: i32, column_z: i32) {
    use mcrs_minecraft_chunk::ChunkBlocks;
    use mcrs_minecraft_engine_dimension::{Dimension, DimensionTypeConfig};
    use mcrs_minecraft_engine_section::{
        ColumnIndex, ColumnSections, ColumnSlot, SectionIndex, SectionStage, SectionStates, Ticking,
    };
    use mcrs_minecraft_heightmap::{
        MotionHeightmap, NoLeavesHeightmap, SolidHeightmap, SurfaceHeightmap,
    };
    use mcrs_voxel::{ColumnPos, SectionPos};
    let stone = crate::support::standalone_corpus()
        .0
        .default_state("minecraft:stone")
        .unwrap();
    let world = server.world();
    let (dimension, config) = world
        .query_filtered::<(Entity, &DimensionTypeConfig), With<Dimension>>()
        .single(world)
        .map(|(entity, config)| (entity, *config))
        .unwrap();
    let min_section = config.min_y >> 4;
    let mut sections = ColumnSections::new(min_section, config.section_count as usize);
    for chunk_y in min_section..min_section + config.section_count as i32 {
        let state = if chunk_y < 4 {
            stone
        } else {
            mcrs_voxel::BlockStateId::AIR
        };
        let section = world.spawn(SectionStage::Loaded).id();
        let pos = SectionPos::new(column_x, chunk_y, column_z);
        let mut index = world.get_mut::<SectionIndex>(dimension).unwrap();
        index.insert(pos, section);
        index.land(
            pos,
            section,
            ChunkBlocks::new(SectionStates::homogeneous(state)),
            None,
            Ticking::Static,
        );
        sections.set_loaded(chunk_y, section);
    }
    let mut surface = mcrs_minecraft_chunk::ColumnHeights::new(
        core::num::NonZeroU32::new(config.height).unwrap(),
        config.min_y,
    );
    for x in 0..16 {
        for z in 0..16 {
            surface.set(x, z, 64);
        }
    }
    let column = world
        .spawn((
            sections,
            SurfaceHeightmap(surface.clone()),
            SolidHeightmap(surface.clone()),
            MotionHeightmap(surface.clone()),
            NoLeavesHeightmap(surface),
        ))
        .id();
    world.get_mut::<ColumnIndex>(dimension).unwrap().insert(
        ColumnPos::new(column_x, column_z),
        ColumnSlot { entity: column },
    );
}

fn place_block_entity(server: &mut PlayServer, entry: GeneratedBlockEntity) {
    use mcrs_minecraft_engine_section::{BlockEntityPos, ColumnSections, InSection, SectionLookup};
    let pos = entry.position();
    let world = server.world();
    let section = world
        .query::<&ColumnSections>()
        .single(world)
        .map(|column| column.lookup(pos.y >> 4))
        .unwrap();
    let SectionLookup::Loaded(section) = section else {
        panic!("the section of {pos:?} is loaded");
    };
    world.spawn((
        BlockEntityPos(mcrs_voxel::BlockPos::new(pos.x, pos.y, pos.z)),
        InSection(section),
        BlockEntity(entry),
    ));
}

pub(crate) fn sent_tree(packets: &[PacketPayload]) -> ClientboundCommands<'_> {
    let bytes = packets
        .iter()
        .find_map(|packet| match packet {
            PacketPayload::Commands(bytes) => Some(bytes),
            _ => None,
        })
        .expect("the player receives its tree on joining");
    let mut slice = bytes.as_ref();
    assert_eq!(
        VarInt::decode(&mut slice).unwrap().0,
        ClientboundCommands::ID
    );
    let tree = ClientboundCommands::decode(&mut slice).unwrap();
    assert!(slice.is_empty(), "the decode ends at the last byte");
    tree
}

fn root_literals(packets: &[PacketPayload]) -> Vec<String> {
    let tree = sent_tree(packets);
    let root = &tree.nodes[tree.root.0 as usize];
    root.children
        .iter()
        .filter_map(|child| match &tree.nodes[child.0 as usize].kind {
            CommandNodeKind::Literal(name) => Some(name.to_string()),
            _ => None,
        })
        .collect()
}

fn replies(packets: &[PacketPayload]) -> Vec<(i32, Vec<String>)> {
    packets
        .iter()
        .filter_map(|packet| match packet {
            PacketPayload::CommandSuggestions(reply) => Some((
                reply.id.0,
                reply
                    .suggestions
                    .iter()
                    .map(|suggestion| suggestion.text.to_string())
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

fn plain(messages: &[Text<Named>]) -> Vec<String> {
    messages
        .iter()
        .map(|message| mcrs_minecraft_text_flatten::plain_text(&Language::default(), message))
        .collect()
}

#[test]
fn an_operator_sees_completes_and_runs_a_plugin_command_that_a_guest_cannot() {
    let mut server = start();
    let (op, packets) = server.join(OPERATOR, "Op");
    let mut literals = root_literals(&packets);
    literals.sort();
    assert_eq!(
        literals,
        [
            "attribute",
            "damage",
            "data",
            "echo",
            "environmentattribute",
            "execute",
            "fill",
            "forceload",
            "gamemode",
            "gamerule",
            "kill",
            "list",
            "locate",
            "shout",
            "summon",
            "teleport",
            "time",
            "tp",
            "weather"
        ]
    );
    let (guest, packets) = server.join(GUEST, "Guest");
    assert_eq!(root_literals(&packets), ["list"]);

    assert_eq!(suggest(&mut server, op, "/ec"), ["echo"]);
    assert!(suggest(&mut server, guest, "/ec").is_empty());

    for (line, reply) in [("echo 3", "echo 3"), ("shout 5", "echo 5")] {
        assert_eq!(
            plain(&chats(&command(&mut server, op, line))),
            [reply],
            "commands that share a handler type each read their own arguments: {line}"
        );
    }
    assert_eq!(
        chats(&command(&mut server, guest, "echo 3")),
        [
            red(translated("command.unknown.command", &[])),
            error_context("", "echo 3", "echo 3")
        ]
    );
    let [too_low, context] = chats(&command(&mut server, op, "echo 0"))
        .try_into()
        .unwrap();
    assert_eq!(
        too_low,
        Text::translate_args(
            "argument.integer.low",
            vec![
                TranslateArg::Number(NbtTag::Int(1)),
                TranslateArg::Number(NbtTag::Int(0))
            ],
        )
        .color(mcrs_minecraft_text::Color::RED),
        "the minimum, then the value, as numbers"
    );
    assert_eq!(context, error_context("echo ", "0", "echo 0"));
}

fn error_context(before: &str, rest: &str, line: &str) -> Text<Named> {
    use mcrs_minecraft_text::Color;
    let mut context = before.to_owned().into_text();
    if !rest.is_empty() {
        context = context.add_child(rest.to_owned().color(Color::RED).underlined());
    }
    context
        .add_child(
            Text::translate("command.context.here", vec![])
                .color(Color::RED)
                .italic(),
        )
        .color(Color::GRAY)
        .on_click_suggest_command(format!("/{line}"))
}

#[test]
fn a_game_mode_change_sends_the_abilities_after_the_game_event() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    let mut flags = Vec::new();
    for mode in ["spectator", "creative", "survival", "creative"] {
        let mut packets = command(&mut server, op, &format!("gamemode {mode}"));
        packets.extend(server.ticks(op, 1));
        let event = packets
            .iter()
            .position(|packet| matches!(packet, PacketPayload::GameEvent(_)));
        let abilities = packets
            .iter()
            .enumerate()
            .find_map(|(at, packet)| match packet {
                PacketPayload::PlayerAbilities(abilities) => Some((at, abilities)),
                _ => None,
            });
        let (Some(event), Some((at, abilities))) = (event, abilities) else {
            panic!("{mode}: {packets:?}");
        };
        assert!(event < at, "{mode}");
        flags.push([
            abilities.invulnerable,
            abilities.flying,
            abilities.may_fly,
            abilities.instant_build,
        ]);
    }
    assert_eq!(
        flags,
        [
            [true, true, true, false],
            [true, true, true, true],
            [false; 4],
            [true, false, true, true],
        ]
    );
}

#[test]
fn an_admin_message_reaches_only_the_other_listed_operators_of_every_dimension() {
    const WATCHER: Uuid = Uuid::from_u128(3);
    let mut app = host_app::make_host_app();
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaChatPlugin);
    app.add_plugins(VanillaCommandsPlugin);
    let mut server = PlayServer::start_in(
        app,
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_nether", "minecraft:the_nether"),
        ],
        &[(OPERATOR, 2), (WATCHER, 2)],
        2,
    );
    let (op, _) = server.join(OPERATOR, "Op");
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    let (watcher, _) = server.join_in(nether, WATCHER, "Watcher");
    let (guest, _) = server.join(GUEST, "Guest");
    server.queue(
        op,
        &ServerboundChatCommand {
            command: Bounded("gamemode spectator"),
        },
    );
    let packets = server.ticks_all(2);
    let admin = Text::translate(
        "chat.type.admin",
        vec![
            "Op".into_text(),
            Text::translate(
                "commands.gamemode.success.self",
                vec![Text::translate("gameMode.spectator", vec![])],
            ),
        ],
    )
    .color(mcrs_minecraft_text::Color::GRAY)
    .italic();
    let admin_to = |session: PlayerSession| -> Vec<Text<Named>> {
        packets
            .iter()
            .filter(|packet| {
                matches!(&packet.target, PacketTarget::PlayerSet(set) if set.contains(&session))
            })
            .filter_map(|packet| match &packet.data {
                PacketPayload::SystemChat(chat) => Some(chat.content.to_text().unwrap().map(&ItemHoverMap).unwrap()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(admin_to(server.session_of(watcher).unwrap()), [admin]);
    assert!(admin_to(server.session_of(guest).unwrap()).is_empty());
    assert!(admin_to(server.session_of(op).unwrap()).is_empty());
}

#[test]
fn a_tick_answers_only_the_latest_request_of_a_player() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    for (id, text) in [(1, "/g"), (2, "/ga"), (3, "/ec")] {
        server.queue(
            op,
            &ServerboundCommandSuggestion {
                id: VarInt(id),
                text: Bounded(text),
            },
        );
    }
    let packets = server.ticks(op, 2);
    assert_eq!(replies(&packets), [(3, vec!["echo".to_owned()])]);
}

#[test]
fn overlong_request_replies_only_to_a_command_block_editor() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    let (guest, _) = server.join(GUEST, "Guest");
    let cases = [
        ("guest at the chat limit", guest, 256, true),
        ("guest past the chat limit", guest, 257, false),
        ("operator at the command block limit", op, 32_500, true),
    ];
    for (case, player, units, answered) in cases {
        let text = format!("/{}", "a".repeat(units - 1));
        let packets = server.send(
            player,
            &ServerboundCommandSuggestion {
                id: VarInt(1),
                text: Bounded(&text),
            },
        );
        assert_eq!(!replies(&packets).is_empty(), answered, "{case}");
    }
}

fn clashing(r: &mut CommandRegistrar<'_, VanillaCommands, ()>) -> Result<Echo, BuildError> {
    let partial = r.literal(NodeId::ROOT, "partial").runs(()).id()?;
    r.literal(NodeId::ROOT, "echo").runs(()).id()?;
    Ok(Echo {
        times: r.arg(partial, "times", IntegerArgument::ANY).id()?,
    })
}

#[test]
fn a_command_whose_nodes_clash_is_not_registered_at_all() {
    let mut app = host_app::make_host_app();
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaChatPlugin);
    app.add_command(echo_at("echo"), run_echo).unwrap();
    let clash = app.add_command(clashing, run_echo);
    assert!(
        matches!(
            clash,
            Err(mcrs_minecraft_command_effects::RegistrationError::Tree(
                mcrs_command_graph::BuildError::Conflict { .. }
            ))
        ),
        "{:?}",
        clash.err()
    );
    let server = PlayServer::start(app, &[], 0);
    let tree = server
        .app
        .world()
        .resource::<mcrs_minecraft_command_context::CommandTree<VanillaCommands>>()
        .graph();
    let names: Vec<&str> = tree
        .node(NodeId::ROOT)
        .unwrap()
        .children()
        .iter()
        .map(|&child| tree.node(child).unwrap().kind().name())
        .collect();
    assert_eq!(names, ["echo"]);
}

pub(crate) fn translated(key: &'static str, with: &[&str]) -> Text<Named> {
    Text::translate(
        key,
        with.iter()
            .map(|&text| text.to_owned().into_text())
            .collect::<Vec<Text<Named>>>(),
    )
}

pub(crate) fn red(text: Text<Named>) -> Text<Named> {
    mcrs_minecraft_text::IntoText::color(text, mcrs_minecraft_text::Color::RED)
}

#[test]
fn execute_conditions_report_their_result_as_the_run_stage() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    server.join(GUEST, "Guest");
    let pass = translated("commands.execute.conditional.pass", &[]);
    let fail = red(translated("commands.execute.conditional.fail", &[]));
    let one = translated("commands.execute.conditional.pass_count", &["1"]);
    let cases = [
        (
            "execute if entity @a",
            vec![translated(
                "commands.execute.conditional.pass_count",
                &["2"],
            )],
        ),
        (
            "execute unless entity @a",
            vec![red(translated(
                "commands.execute.conditional.fail_count",
                &["2"],
            ))],
        ),
        ("execute unless entity @a[name=Nobody]", vec![pass.clone()]),
        ("execute if entity @a[name=Nobody]", vec![fail]),
        ("execute as @a if entity @s", vec![one.clone(), one]),
        ("execute if dimension minecraft:overworld", vec![pass]),
        (
            "execute if dimension minecraft:the_nether",
            vec![red(translated(
                "argument.dimension.invalid",
                &["minecraft:the_nether"],
            ))],
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), expected, "{line}");
    }
}

#[test]
fn execute_tests_a_predicate_by_its_definition_and_refuses_an_unknown_one() {
    let mut app = command_host(Limits::default());
    install_item_table(app.world_mut(), test_item_table()).unwrap();
    app.add_plugins(VanillaBlocksPlugin::default());
    let mut server = PlayServer::start_in(
        app,
        &[("minecraft:overworld", "minecraft:overworld")],
        &[(OPERATOR, 2)],
        0,
    );
    let (op, _) = server.join(OPERATOR, "Op");
    let pass = translated("commands.execute.conditional.pass", &[]);
    let fail = red(translated("commands.execute.conditional.fail", &[]));
    let cases = [
        (
            r#"execute if predicate {type:"minecraft:random_chance",chance:1.0f}"#,
            pass.clone(),
        ),
        (
            r#"execute if predicate {type:"minecraft:random_chance",chance:0.0f}"#,
            fail.clone(),
        ),
        (
            r#"execute unless predicate {type:"minecraft:random_chance",chance:0.0f}"#,
            pass.clone(),
        ),
        (
            r#"execute if predicate {type:"minecraft:entity_properties",entity:"this",predicate:{entity_type:"minecraft:player"}}"#,
            pass,
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), [expected], "{line}");
    }
    let unknown = command(&mut server, op, "execute if predicate minecraft:nope");
    assert_eq!(
        chats(&unknown).first(),
        Some(&red(said(
            "argument.resource_or_id.no_such_element",
            vec![name("minecraft:nope"), name("minecraft:predicate")],
        )))
    );
}

#[test]
fn execute_predicate_sees_the_rain_of_the_host() {
    let mut app = command_host(Limits::default());
    app.insert_resource(Weather {
        raining: true,
        ..Weather::default()
    });
    install_item_table(app.world_mut(), test_item_table()).unwrap();
    app.add_plugins(VanillaBlocksPlugin::default());
    let mut server = PlayServer::start_in(
        app,
        &[("minecraft:overworld", "minecraft:overworld")],
        &[(OPERATOR, 2)],
        0,
    );
    let (op, _) = server.join(OPERATOR, "Op");
    let pass = translated("commands.execute.conditional.pass", &[]);
    let fail = red(translated("commands.execute.conditional.fail", &[]));
    let cases = [
        (
            r#"execute if predicate {type:"minecraft:weather_check",raining:true}"#,
            pass,
        ),
        (
            r#"execute if predicate {type:"minecraft:weather_check",raining:false}"#,
            fail,
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), [expected], "{line}");
    }
}

#[test]
fn execute_modifies_the_source_of_each_later_stage() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    let (guest, _) = server.join(GUEST, "Guest");
    let cases = [
        (
            "execute positioned 1 64 1 run tp @s ~ ~ ~",
            (1.5, 64.0, 1.5),
            None,
        ),
        (
            "execute positioned 1.7 64 -0.2 align xz run tp @s ~ ~ ~",
            (1.0, 64.0, -1.0),
            None,
        ),
        (
            "execute positioned 0.5 64 0.5 facing 10.5 64 0.5 run tp @s ~ ~ ~ ~ ~",
            (0.5, 64.0, 0.5),
            Some((-90.0, 0.0)),
        ),
        (
            "execute positioned 0.5 64 0.5 facing 0.5 64 10.5 run tp @s ~ ~ ~ ~ ~",
            (0.5, 64.0, 0.5),
            Some((0.0, 0.0)),
        ),
        (
            "execute rotated 30 0 rotated ~15 0 run tp @s ~ ~ ~ ~ ~",
            (0.5, 64.0, 0.5),
            Some((45.0, 0.0)),
        ),
        (
            "execute positioned 5 70 5 positioned as Op run tp @s ~ ~ ~",
            (0.5, 64.0, 0.5),
            None,
        ),
    ];
    for (line, (x, y, z), rotation) in cases {
        command(&mut server, op, line);
        let transform = transform(&mut server, op);
        assert_eq!(transform.translation, DVec3::new(x, y, z), "{line}");
        if let Some((yaw, pitch)) = rotation {
            assert_eq!(
                (transform.rotation.yaw(), transform.rotation.pitch()),
                (yaw, pitch),
                "{line}"
            );
        }
    }
    let packets = command(
        &mut server,
        op,
        "execute positioned 0.5 64 0.5 anchored eyes facing 0.5 64 10.5 run tp @s ~ ~ ~ ~ ~",
    );
    assert_eq!(
        chats(&packets),
        [translated(
            "commands.teleport.success.location.single",
            &["Op", "0.500000", "64.000000", "0.500000"]
        )]
    );
    let rotation = transform(&mut server, op).rotation;
    let looks_down = 1.62f32.atan2(10.0).to_degrees();
    assert!(
        rotation.yaw().abs() < 1e-3 && (rotation.pitch() - looks_down).abs() < 1e-3,
        "the player looks from its eyes 1.62 above the target 10 blocks south: {rotation:?}"
    );

    command(&mut server, op, "execute as Guest run tp @s 20 70 20");
    assert_eq!(
        transform(&mut server, guest).translation,
        DVec3::new(20.5, 70.0, 20.5)
    );
    command(&mut server, op, "execute at Guest run tp @s ~ ~ ~");
    assert_eq!(
        transform(&mut server, op).translation,
        DVec3::new(20.5, 70.0, 20.5)
    );
    command(&mut server, op, "execute as @a run tp @s 3 80 3");
    assert_eq!(
        transform(&mut server, guest).translation,
        DVec3::new(3.5, 80.0, 3.5)
    );
}

#[test]
fn execute_reports_errors_only_outside_a_fork() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    let invalid = red(translated("commands.teleport.invalidPosition", &[]));
    let cases = [
        (
            "execute positioned ~ ~ ~ run tp @s 0 25000000 0",
            vec![invalid],
        ),
        ("execute as @s run tp @s 0 25000000 0", vec![]),
    ];
    for (line, expected) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), expected, "{line}");
    }
}

#[test]
fn execute_stops_at_the_fork_and_sequence_limits() {
    let mut server = with_limits(Limits {
        forks: 1,
        ..Limits::default()
    });
    let (op, _) = server.join(OPERATOR, "Op");
    assert_eq!(
        chats(&command(
            &mut server,
            op,
            "execute positioned ~ ~ ~ run tp @s 1 64 1"
        )),
        [red(translated("command.forkLimit", &["1"]))]
    );

    let mut server = with_limits(Limits {
        sequence: 2,
        ..Limits::default()
    });
    let (op, _) = server.join(OPERATOR, "Op");
    let (guest, _) = server.join(GUEST, "Guest");
    let told = chats(&command(&mut server, op, "execute as @a run tp @s 1 64 1"));
    let at = |server: &mut PlayServer, player| transform(server, player).translation;
    assert_eq!(
        (told, at(&mut server, op), at(&mut server, guest)),
        (
            vec![translated(
                "commands.teleport.success.location.single",
                &["Op", "1.500000", "64.000000", "1.500000"]
            )],
            DVec3::new(1.5, 64.0, 1.5),
            DVec3::new(8.5, 64.0, 8.5)
        ),
        "one stage and the run of the first player fit in a sequence of 2"
    );
}

#[test]
fn execute_reads_the_blocks_and_heights_of_loaded_chunks() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    load_stone_column(&mut server);
    let pass = translated("commands.execute.conditional.pass", &[]);
    let fail = red(translated("commands.execute.conditional.fail", &[]));
    let unloaded = red(translated("argument.pos.unloaded", &[]));
    let cases = [
        ("execute if loaded ~ ~ ~", pass.clone()),
        ("execute if loaded 100000 64 100000", fail.clone()),
        ("execute if loaded ~ 99999 ~", pass.clone()),
        ("execute if block ~ ~-1 ~ minecraft:stone", pass.clone()),
        ("execute if block ~ ~ ~ air", pass.clone()),
        ("execute unless block ~ ~-1 ~ stone", fail.clone()),
        ("execute if block ~ ~ ~ stone", fail.clone()),
        (
            "execute if block ~ ~-1 ~ #minecraft:base_stone_overworld",
            pass.clone(),
        ),
        (
            "execute if block ~ ~ ~ #minecraft:base_stone_overworld",
            fail.clone(),
        ),
        (
            "execute unless block ~ ~-1 ~ #minecraft:base_stone_overworld",
            fail,
        ),
        (
            "execute unless block ~ ~ ~ #minecraft:base_stone_overworld",
            pass.clone(),
        ),
        (
            "execute if block ~ 1000 ~ air",
            red(translated("argument.pos.outofworld", &[])),
        ),
        ("execute if block 100000 64 100000 stone", unloaded.clone()),
        (
            "execute positioned 100000 64 100000 positioned over world_surface run tp @s ~ ~ ~",
            unloaded,
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), [expected], "{line}");
    }
    assert!(
        chats(&command(
            &mut server,
            op,
            "execute as @s if block 100000 64 100000 stone run tp @s 0 64 0"
        ))
        .is_empty()
    );
    command(
        &mut server,
        op,
        "execute positioned 3.5 100 4.5 positioned over world_surface run tp @s ~ ~ ~",
    );
    assert_eq!(
        transform(&mut server, op).translation,
        DVec3::new(3.5, 64.0, 4.5)
    );
}

#[test]
fn execute_tests_the_saved_data_of_a_block_entity() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    load_stone_column(&mut server);
    place_block_entity(
        &mut server,
        GeneratedBlockEntity::chest(
            mcrs_voxel::BlockPos::new(8, 63, 8),
            "minecraft:chests/simple_dungeon".to_owned(),
            5,
        ),
    );
    place_block_entity(
        &mut server,
        GeneratedBlockEntity::Chest(mcrs_minecraft_block_entity::ContainerData {
            x: 9,
            y: 63,
            z: 8,
            loot_table: None,
            loot_table_seed: 0,
            items: Vec::new(),
            custom_name: None,
            components: None,
        }),
    );
    let pass = translated("commands.execute.conditional.pass", &[]);
    let fail = red(translated("commands.execute.conditional.fail", &[]));
    let cases = [
        ("execute if block ~1 ~-1 ~ stone{Items:[]}", pass.clone()),
        ("execute if block ~ ~-1 ~ stone{Items:[]}", fail.clone()),
        ("execute if block ~ ~-1 ~ stone{}", pass.clone()),
        (
            "execute if block ~ ~-1 ~ stone{x:8,y:63,z:8,id:\"minecraft:chest\",components:{}}",
            pass.clone(),
        ),
        (
            "execute if block ~ ~-1 ~ stone{LootTable:\"minecraft:chests/simple_dungeon\",LootTableSeed:5L}",
            pass,
        ),
        ("execute if block ~ ~-2 ~ stone{}", fail),
    ];
    for (line, expected) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), [expected], "{line}");
    }
}

pub(crate) const THIRD: Uuid = Uuid::from_u128(3);

pub(crate) fn two_dimensions(limits: Limits) -> (PlayServer, Entity, Entity) {
    let mut server = start_in(
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_nether", "minecraft:the_nether"),
        ],
        limits,
    );
    let (op, _) = server.join(OPERATOR, "Op");
    server.join(GUEST, "Guest");
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    let (player, _) = server.join_in(nether, THIRD, "Nether");
    (server, op, player)
}

#[test]
fn execute_in_runs_the_rest_of_the_line_in_the_named_dimension() {
    let (mut server, op, player) = two_dimensions(Limits::default());
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    let pass = translated("commands.execute.conditional.pass", &[]);
    let cases = [
        (
            "execute in minecraft:the_nether if dimension minecraft:the_nether",
            vec![pass.clone()],
        ),
        (
            "execute in minecraft:overworld if dimension minecraft:overworld",
            vec![pass],
        ),
        (
            "execute in minecraft:the_nether if entity @a",
            vec![translated(
                "commands.execute.conditional.pass_count",
                &["3"],
            )],
        ),
        (
            "execute in minecraft:the_nether if entity @a[distance=0..]",
            vec![translated(
                "commands.execute.conditional.pass_count",
                &["1"],
            )],
        ),
        (
            "execute in minecraft:the_nether in minecraft:overworld if entity @a[distance=0..]",
            vec![translated(
                "commands.execute.conditional.pass_count",
                &["2"],
            )],
        ),
        (
            "execute in minecraft:nowhere run tp Nether 0 64 0",
            vec![red(translated(
                "argument.dimension.invalid",
                &["minecraft:nowhere"],
            ))],
        ),
        (
            "execute as @s in minecraft:nowhere run tp Nether 0 64 0",
            vec![],
        ),
        (
            "execute in minecraft:the_nether run tp Nobody 0 64 0",
            vec![red(translated("argument.entity.notfound.entity", &[]))],
        ),
    ];
    for (line, expected) in cases {
        let mut packets = command(&mut server, op, line);
        packets.extend(server.ticks(op, 1));
        assert_eq!(chats(&packets), expected, "{line}");
    }

    let packets = command(
        &mut server,
        op,
        "execute positioned 800.0 64 -160.0 in minecraft:the_nether run tp Nether ~ ~ ~",
    );
    assert_eq!(
        chats(&packets),
        [translated(
            "commands.teleport.success.location.single",
            &["Nether", "100.000000", "64.000000", "-20.000000"]
        )],
        "the operator hears from the Nether"
    );
    assert_eq!(
        transform_in(&mut server, nether, player).translation,
        DVec3::new(100.0, 64.0, -20.0)
    );
}

#[test]
fn suggestions_name_the_players_and_the_dimensions_that_run_anywhere() {
    let (mut server, op, _) = two_dimensions(Limits::default());
    let cases: [(&str, &[&str]); 2] = [
        ("/tp N", &["Nether"]),
        (
            "/execute in ",
            &["minecraft:overworld", "minecraft:the_nether"],
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(suggest(&mut server, op, text), expected, "{text}");
    }
}

#[test]
fn a_forked_chain_keeps_its_fork_and_its_cost_in_the_dimension_it_moves_to() {
    let (mut server, op, _) = two_dimensions(Limits::default());
    let line = "execute as @a in minecraft:the_nether run tp Nether 0 64 0";
    let moved = translated(
        "commands.teleport.success.location.single",
        &["Nether", "0.500000", "64.000000", "0.500000"],
    );
    assert_eq!(
        chats(&command(&mut server, op, line)),
        [moved.clone(), moved.clone(), moved.clone()]
    );
    assert!(
        chats(&command(
            &mut server,
            op,
            "execute as @a in minecraft:the_nether run tp Nobody 0 64 0"
        ))
        .is_empty()
    );

    let (mut server, op, _) = two_dimensions(Limits {
        sequence: 3,
        ..Limits::default()
    });
    assert_eq!(
        chats(&command(&mut server, op, line)),
        [moved],
        "two stages and one run fit in a sequence of 3"
    );
}

type MessageArg = mcrs_minecraft_text::TranslateArg<mcrs_minecraft_item::ItemValue<Named>>;

pub(crate) fn said(key: &'static str, with: Vec<MessageArg>) -> Text<Named> {
    Text::translate_args(key, with)
}

pub(crate) fn name(id: &str) -> MessageArg {
    id.to_owned().into()
}

#[test]
fn game_mode_set_before_dimension_change_reaches_own_entry() {
    let mut server = start_in(
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_end", "minecraft:the_end"),
        ],
        Limits::default(),
    );
    let (op, _) = server.join(OPERATOR, "Op");
    let (guest, _) = server.join(GUEST, "Guest");
    server.queue(
        op,
        &ServerboundChatCommand {
            command: Bounded("gamemode spectator"),
        },
    );
    server.queue(
        op,
        &ServerboundChatCommand {
            command: Bounded("execute in minecraft:the_end run tp @s 0 100 0"),
        },
    );

    let (op, guest) = (
        server.session_of(op).unwrap(),
        server.session_of(guest).unwrap(),
    );
    let packets = server.ticks_all(3);

    let mut modes: Vec<GameMode> = Vec::new();
    for (id, body) in host_app::player_info(&host_app::sent_to(op, packets.clone())) {
        if id != ClientboundPlayerInfoUpdate::ID {
            continue;
        }
        let update = ClientboundPlayerInfoUpdate::decode(&mut body.as_slice()).unwrap();
        if update.actions.update_game_mode() {
            modes.extend(
                update
                    .entries
                    .iter()
                    .filter(|entry| entry.player_uuid == OPERATOR)
                    .map(|entry| entry.game_mode),
            );
        }
    }
    assert_eq!(modes, [GameMode::Spectator]);
    assert!(
        !host_app::player_info(&host_app::sent_to(guest, packets))
            .iter()
            .any(|(id, _)| *id == ClientboundPlayerInfoRemove::ID),
        "PLIST-SCP-001: a player in another dimension stays in the player list"
    );
}

#[test]
fn execute_in_moves_the_source_player_to_another_dimension() {
    use mcrs_minecraft_protocol_clientbound::{PositionFlag as F, PositionFlags};
    let mut server = start_in(
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_end", "minecraft:the_end"),
        ],
        Limits::default(),
    );
    let (op, _) = server.join(OPERATOR, "Op");
    let overworld = server.dim;
    let end = host_app::label_of(&server.app, "minecraft:the_end");

    let packets = command(
        &mut server,
        op,
        "execute in minecraft:the_end run tp @s 0 100 0",
    );

    assert!(server.player_in(overworld, op).is_none());
    assert_eq!(
        transform_in(&mut server, end, op).translation,
        DVec3::new(0.5, 100.0, 0.5)
    );
    let flags: Vec<_> = packets
        .iter()
        .filter_map(|packet| match packet {
            PacketPayload::PlayerPosition(position) => Some(position.flags),
            _ => None,
        })
        .collect();
    assert_eq!(
        flags,
        [PositionFlags::from_iter([F::XRot, F::YRot])],
        "the position is absolute"
    );
    assert_eq!(
        chats(&packets),
        [translated(
            "commands.teleport.success.location.single",
            &["Op", "0.500000", "100.000000", "0.500000"]
        )]
    );
    assert_eq!(
        chats(&command(
            &mut server,
            op,
            "execute in minecraft:the_end if entity @a[distance=..5]"
        )),
        [translated(
            "commands.execute.conditional.pass_count",
            &["1"]
        )],
        "the next command finds the player where it went"
    );
}

fn anchor_of(server: &mut PlayServer, uuid: Uuid) -> Entity {
    let world = server.app.world_mut();
    world
        .query::<(Entity, &mcrs_minecraft_engine_shared::GameProfile)>()
        .iter(world)
        .find(|(_, profile)| profile.id == uuid)
        .map(|(anchor, _)| anchor)
        .unwrap()
}

fn mode_in(server: &mut PlayServer, dim: Entity, anchor: Entity) -> GameMode {
    use mcrs_minecraft_game_mode::PlayerGameMode;
    let player = server.player_in(dim, anchor).unwrap();
    server
        .world_in(dim)
        .get::<PlayerGameMode>(player)
        .unwrap()
        .0
}

fn told(
    packets: &[mcrs_minecraft_engine_bus::OutboundPlayerPacket],
    session: PlayerSession,
) -> Vec<Text<Named>> {
    packets
        .iter()
        .filter(|packet| matches!(packet.target, PacketTarget::SinglePlayer(target) if target == session))
        .filter_map(|packet| match &packet.data {
            PacketPayload::SystemChat(chat) => Some(chat.content.to_text().unwrap().map(&ItemHoverMap).unwrap()),
            _ => None,
        })
        .collect()
}

#[test]
fn gamemode_changes_every_dimension_unless_selector_is_world_limited() {
    let (mut server, op, nether_player) = two_dimensions(Limits::default());
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    let overworld = server.dim;
    let guest = anchor_of(&mut server, GUEST);
    let mode = || Text::translate("gameMode.adventure", vec![]);

    command(&mut server, op, "gamemode survival @a[distance=..5]");
    assert_eq!(
        mode_in(&mut server, nether, nether_player),
        GameMode::Creative
    );
    assert_eq!(mode_in(&mut server, overworld, guest), GameMode::Survival);

    server.queue(
        op,
        &ServerboundChatCommand {
            command: Bounded("gamemode adventure @a"),
        },
    );
    let packets = server.ticks_all(3);
    assert_eq!(
        mode_in(&mut server, nether, nether_player),
        GameMode::Adventure
    );
    assert_eq!(
        told(&packets, server.session_of(op).unwrap()),
        [
            Text::translate("commands.gamemode.success.self", vec![mode()]),
            Text::translate(
                "commands.gamemode.success.other",
                vec!["Guest".into_text(), mode()]
            ),
            Text::translate(
                "commands.gamemode.success.other",
                vec!["Nether".into_text(), mode()]
            ),
        ]
    );
    assert_eq!(
        told(&packets, server.session_of(nether_player).unwrap()),
        [Text::translate("gameMode.changed", vec![mode()])]
    );
    assert!(
        packets.iter().any(|packet| matches!(packet.target, PacketTarget::SinglePlayer(target) if Some(target) == server.session_of(nether_player))
            && matches!(packet.data, PacketPayload::GameEvent(_))),
        "the player in the Nether hears of its new mode from its own dimension"
    );
}

#[test]
fn a_target_that_an_earlier_stage_changed_is_not_changed_again() {
    let (mut server, op, nether_player) = two_dimensions(Limits::default());
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    command(&mut server, op, "gamemode survival @a");
    server.ticks_all(3);
    server.queue(
        op,
        &ServerboundChatCommand {
            command: Bounded("execute as @a run gamemode creative @a"),
        },
    );
    let packets = server.ticks_all(3);
    let mode = || Text::translate("gameMode.creative", vec![]);
    assert_eq!(
        told(&packets, server.session_of(op).unwrap()),
        [
            Text::translate("commands.gamemode.success.self", vec![mode()]),
            Text::translate(
                "commands.gamemode.success.other",
                vec!["Guest".into_text(), mode()]
            ),
            Text::translate(
                "commands.gamemode.success.other",
                vec!["Nether".into_text(), mode()]
            ),
        ]
    );
    assert_eq!(
        told(&packets, server.session_of(nether_player).unwrap()),
        [Text::translate("gameMode.changed", vec![mode()])]
    );
    assert_eq!(
        mode_in(&mut server, nether, nether_player),
        GameMode::Creative
    );
}

#[test]
fn nearest_compares_coordinates_across_dimensions_and_later_commands_see_the_moves() {
    let (mut server, op, nether_player) = two_dimensions(Limits::default());
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    let overworld = server.dim;
    let guest = anchor_of(&mut server, GUEST);
    command(&mut server, op, "tp Guest 13.5 64 8.5");
    command(
        &mut server,
        op,
        "execute in minecraft:the_nether run tp Nether 9.5 64 8.5",
    );
    assert_eq!(
        transform_in(&mut server, nether, nether_player).translation,
        DVec3::new(9.5, 64.0, 8.5)
    );

    command(&mut server, op, "tp @p[name=!Op] ~ ~ ~");
    server.ticks_all(1);
    assert!(server.player_in(nether, nether_player).is_none());
    assert_eq!(
        transform_in(&mut server, overworld, nether_player).translation,
        DVec3::new(8.5, 64.0, 8.5),
        "the player in the Nether at distance 1 is nearer than the guest at distance 5"
    );
    assert_eq!(
        transform_in(&mut server, overworld, guest).translation,
        DVec3::new(13.5, 64.0, 8.5)
    );

    command(
        &mut server,
        op,
        "execute in minecraft:the_nether run tp Guest 0 64 0",
    );
    let moved = chats(&command(&mut server, op, "tp @a 0 64 0"));
    assert_eq!(
        moved,
        [translated(
            "commands.teleport.success.location.multiple",
            &["3", "0.500000", "64.000000", "0.500000"]
        )]
    );
    assert!(server.player_in(nether, guest).is_none());
    assert_eq!(
        chats(&command(
            &mut server,
            op,
            "execute if entity @a[distance=..2]"
        )),
        [translated(
            "commands.execute.conditional.pass_count",
            &["3"]
        )]
    );
}

#[derive(Clone, Copy)]
struct Mark(PlayerSession);

#[derive(Resource, Default)]
struct Marks(Vec<(usize, DVec3)>);

fn mark(worlds: &mut Worlds, Mark(player): Mark) {
    let Some(entry) = worlds.targets().players.get(player) else {
        return;
    };
    let (dimension, held) = (entry.dimension, entry.transform);
    worlds
        .world_mut()
        .get_resource_or_init::<Marks>()
        .0
        .push((dimension, held.translation));
}

fn bounce(
    In(call): In<Call<(), ()>>,
    context: VanillaContext,
    mut output: CommandOutput,
    mut teleports: ResMut<EffectQueue<TeleportPlayer>>,
    mut marks: ResMut<EffectQueue<Mark>>,
) -> CommandResult {
    let player = call.invocation.source.player.unwrap();
    let labels: Vec<Entity> = context
        .targets()
        .dimensions
        .iter()
        .map(|d| d.label)
        .collect();
    for (label, x) in [(labels[1], 3.5), (labels[0], 7.5)] {
        let to = Teleport {
            dimension: label,
            position: DVec3::new(x, 64.0, 0.5),
            rotation: None,
            relative_position: BVec3::FALSE,
            relative_rotation: RelativeRotation {
                yaw: true,
                pitch: true,
            },
            facing: None,
            anchor: LookAnchor::Feet,
        };
        output.effect(&mut teleports, TeleportPlayer { player, to });
        output.effect(&mut marks, Mark(player));
    }
    Ok(1)
}

#[test]
fn the_effects_of_one_run_apply_in_the_order_of_writing_across_effect_types() {
    let mut app = host_app::make_host_app();
    app.add_plugins(WorldClockPlugin);
    app.insert_resource(AdvanceTime(false));
    app.add_plugins(WorldClockHostPlugin);
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    app.add_plugins(VanillaChatPlugin);
    app.add_plugins(VanillaCommandsPlugin);
    app.add_command_effect(mark);
    app.add_command(
        |r: &mut CommandRegistrar<'_, VanillaCommands, ()>| {
            r.literal(NodeId::ROOT, "bounce").runs(()).id()?;
            Ok(())
        },
        bounce,
    )
    .unwrap();
    let mut server = PlayServer::start_in(
        app,
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_nether", "minecraft:the_nether"),
        ],
        &[(OPERATOR, 2)],
        0,
    );
    let (op, _) = server.join(OPERATOR, "Op");
    command(&mut server, op, "bounce");
    assert_eq!(
        server.world().resource::<Marks>().0,
        [
            (1, DVec3::new(3.5, 64.0, 0.5)),
            (0, DVec3::new(7.5, 64.0, 0.5))
        ]
    );
    let overworld = server.dim;
    assert_eq!(
        transform_in(&mut server, overworld, op).translation,
        DVec3::new(7.5, 64.0, 0.5)
    );
}

fn client_tree_of(
    packets: &[PacketPayload],
) -> mcrs_minecraft_command_argument_vanilla::ClientGraph {
    let decoded = sent_tree(packets);
    let graph =
        mcrs_minecraft_command_argument_vanilla::client_tree(&decoded.nodes, decoded.root, &[])
            .unwrap();
    assert_eq!(graph.node_count(), decoded.nodes.len());
    graph
}

#[test]
fn the_client_parses_the_tree_it_receives_and_shows_the_usage_of_the_caret() {
    use mcrs_minecraft_chat_client::{ChatAbilities, CommandInput, Context, Hint, RequestIds};
    use mcrs_minecraft_command::{NoLookup, Source};
    let mut server = start();
    let (_, packets) = server.join(OPERATOR, "Op");
    let tree = client_tree_of(&packets);
    let source = Source::new(CommandLevel::Gamemasters, &NoLookup);
    let cx = Context {
        tree: &tree,
        source: &source,
        abilities: ChatAbilities::default(),
        auto_suggest: true,
        completions: &[],
    };
    let mut input = CommandInput::default();
    let mut ids = RequestIds::default();
    let mut lines = |line: &str| -> Vec<String> {
        assert_eq!(
            input.refresh(line, line.len(), &cx, &mut ids),
            None,
            "{line}"
        );
        input
            .hints()
            .iter()
            .map(|hint| match hint {
                Hint::Usage(range) => input.usage_text(range.clone()).to_owned(),
                other => format!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(
        lines("/execute in minecraft:the_end run tp "),
        [
            "<location>",
            "<destination>",
            "<targets> (<location>|<destination>)",
        ],
        "after `run` the parse continues at the root"
    );
    assert_eq!(lines("/gamemode creative "), ["[<target>]"]);
    let line = "/execute in minecraft:the_end run tp @s ";
    assert_eq!(input.refresh(line, line.len(), &cx, &mut ids), None);
    let [Hint::Error(error)] = input.hints() else {
        panic!("{:?}", input.hints());
    };
    assert_eq!(
        (error.kind, error.position),
        (ErrorKind::Library(LibraryError::UnknownArgument), 39),
        "a separator with nothing after it is trailing data, and the destination has no child"
    );
    let highlights: Vec<_> = input
        .highlights()
        .iter()
        .map(|&(span, _)| span.start..span.end)
        .collect();
    assert_eq!(
        highlights,
        [37..39, 39..40],
        "only the argument after `run` has a colour"
    );
}

#[test]
fn an_observer_that_cancels_a_command_reads_the_targets_of_the_pass() {
    fn cancel_for_known_players(
        mut event: bevy_ecs::prelude::On<CommandEvent>,
        targets: bevy_ecs::prelude::Res<CommandTargets>,
    ) {
        let event = event.event_mut();
        event.cancelled = targets
            .players
            .iter()
            .any(|player| player.entity == Some(event.player()));
    }
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    let dim = server.dim;
    server.world_in(dim).add_observer(cancel_for_known_players);

    assert_eq!(
        chats(&command(&mut server, op, "echo 3")),
        Vec::<Text<Named>>::new()
    );
}

#[test]
fn locate_reports_what_it_cannot_find_and_values_that_do_not_exist() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    let text = |key: &'static str, value: &str| red(translated(key, &[value]));
    let biome = "minecraft:worldgen/biome";
    let structure = "minecraft:worldgen/structure";
    let cases = [
        (
            "locate structure minecraft:nope",
            red(said(
                "argument.resource.not_found",
                vec![name("minecraft:nope"), name(structure)],
            )),
        ),
        (
            "locate structure #minecraft:nope",
            red(said(
                "argument.resource_tag.not_found",
                vec![name("minecraft:nope"), name(structure)],
            )),
        ),
        (
            "locate structure minecraft:village_plains",
            text(
                "commands.locate.structure.not_found",
                "minecraft:village_plains",
            ),
        ),
        (
            "locate biome minecraft:nope",
            red(said(
                "argument.resource.not_found",
                vec![name("minecraft:nope"), name(biome)],
            )),
        ),
        (
            "locate biome #minecraft:nope",
            red(said(
                "argument.resource_tag.not_found",
                vec![name("minecraft:nope"), name(biome)],
            )),
        ),
        (
            "locate poi minecraft:home",
            text("commands.locate.poi.not_found", "minecraft:home"),
        ),
    ];
    for (line, expected) in cases {
        assert_eq!(
            chats(&command(&mut server, op, line)).first(),
            Some(&expected),
            "{line}"
        );
    }
}

#[test]
fn data_get_entity_reads_a_player_through_the_player_file_codec() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");

    let [whole] = chats(&command(&mut server, op, "data get entity @p"))
        .try_into()
        .unwrap();
    let TextContent::Translate {
        translate, with, ..
    } = &whole.content
    else {
        panic!("{whole:?}");
    };
    assert_eq!(translate, "commands.data.entity.query");
    let [TranslateArg::Text(_), TranslateArg::Text(data)] = with.as_slice() else {
        panic!("{with:?}");
    };
    let data = plain(std::slice::from_ref(data)).concat();
    for entry in [
        "Pos: [8.5d, 64.0d, 8.5d]",
        "playerGameType: 1",
        "foodLevel: 20",
        "Dimension: \"minecraft:overworld\"",
    ] {
        assert!(data.contains(entry), "{entry} in {data}");
    }
    assert!(!data.contains("DataVersion"), "{data}");

    let cases = [
        (
            "data get entity @p Pos",
            said(
                "commands.data.entity.query",
                vec![name("Op"), name("[8.5d, 64.0d, 8.5d]")],
            ),
        ),
        (
            "data get entity @p foodSaturationLevel -0.004",
            said(
                "commands.data.entity.get",
                vec![
                    name("foodSaturationLevel"),
                    name("Op"),
                    name("-0.00"),
                    (-1).into(),
                ],
            ),
        ),
        (
            "data get entity @p Pos 2",
            red(said("commands.data.get.invalid", vec![name("Pos")])),
        ),
        (
            "data get entity @p NoSuchKey",
            red(said(
                "arguments.nbtpath.nothing_found",
                vec![name("NoSuchKey")],
            )),
        ),
    ];
    for (line, message) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), [message], "{line}");
    }
}

#[test]
fn data_get_block_reads_the_saved_data_of_a_block_entity() {
    let mut server = start();
    let (op, _) = server.join(OPERATOR, "Op");
    load_stone_column(&mut server);
    place_block_entity(
        &mut server,
        GeneratedBlockEntity::chest(
            mcrs_voxel::BlockPos::new(8, 63, 8),
            "minecraft:chests/simple_dungeon".to_owned(),
            5,
        ),
    );

    let [whole] = chats(&command(&mut server, op, "data get block 8 63 8"))
        .try_into()
        .unwrap();
    let TextContent::Translate {
        translate, with, ..
    } = &whole.content
    else {
        panic!("{whole:?}");
    };
    assert_eq!(translate, "commands.data.block.query");
    let [_, _, _, TranslateArg::Text(data)] = with.as_slice() else {
        panic!("{with:?}");
    };
    let data = plain(std::slice::from_ref(data)).concat();
    for entry in [
        "id: \"minecraft:chest\"",
        "x: 8",
        "y: 63",
        "components: {}",
        "LootTableSeed: 5L",
    ] {
        assert!(data.contains(entry), "{entry} in {data}");
    }

    let invalid = red(said("commands.data.block.invalid", vec![]));
    let cases = [
        (
            "data get block 8 63 8 id",
            said(
                "commands.data.block.query",
                vec![8.into(), 63.into(), 8.into(), name("\"minecraft:chest\"")],
            ),
        ),
        (
            "data get block 8 63 8 x 2",
            said(
                "commands.data.block.get",
                vec![
                    name("x"),
                    8.into(),
                    63.into(),
                    8.into(),
                    name("2.00"),
                    16.into(),
                ],
            ),
        ),
        ("data get block 8 62 8", invalid.clone()),
        ("data get block 8 62 8 x", invalid),
        (
            "data get block 8 1000 8",
            red(said("argument.pos.outofworld", vec![])),
        ),
        (
            "data get block 100000 63 100000",
            red(said("argument.pos.unloaded", vec![])),
        ),
    ];
    for (line, message) in cases {
        assert_eq!(chats(&command(&mut server, op, line)), [message], "{line}");
    }
}

#[test]
fn list_names_every_player_in_join_order_with_the_configured_limit() {
    use mcrs_minecraft_engine_login::login::JoinLimits;
    use mcrs_minecraft_resource::{ResourceKeyBuf, ResourceLocationBuf};
    use mcrs_minecraft_text::{Color, HoverEvent};
    let mut app = command_host(Limits::default());
    app.insert_resource(JoinLimits {
        max_players: 7,
        ..JoinLimits::default()
    });
    let mut server = PlayServer::start_in(
        app,
        &[
            ("minecraft:overworld", "minecraft:overworld"),
            ("minecraft:the_nether", "minecraft:the_nether"),
        ],
        &[],
        0,
    );
    let nether = host_app::label_of(&server.app, "minecraft:the_nether");
    server.join_in(nether, THIRD, "Zoe");
    let (amy, _) = server.join(GUEST, "Amy");
    let name = |player: &str, uuid: Uuid| {
        let mut text = player
            .to_owned()
            .into_text()
            .on_click_suggest_command(format!("/tell {player} "))
            .insertion(player.to_owned());
        text.style.hover_event = Some(HoverEvent::ShowEntity {
            id: ResourceKeyBuf::from_location(
                ResourceLocationBuf::new("minecraft", "player").unwrap(),
            ),
            uuid,
            name: Some(player.to_owned().into_text()),
        });
        text
    };
    let id = |player: &str, uuid: &str| translated("commands.list.nameAndId", &[player, uuid]);
    let players = |list: Text<Named>| {
        Text::translate_args(
            "commands.list.players",
            vec![
                TranslateArg::from(2),
                TranslateArg::from(7),
                TranslateArg::Text(list),
            ],
        )
    };
    let separator = || ", ".into_text().color(Color::GRAY);

    assert_eq!(
        chats(&command(&mut server, amy, "list")),
        [players(
            Text::text("")
                .add_child(name("Zoe", THIRD))
                .add_child(separator())
                .add_child(name("Amy", GUEST))
        )]
    );
    assert_eq!(
        chats(&command(&mut server, amy, "list uuids")),
        [players(
            Text::text("")
                .add_child(id("Zoe", "00000000-0000-0000-0000-000000000003"))
                .add_child(separator())
                .add_child(id("Amy", "00000000-0000-0000-0000-000000000002"))
        )]
    );
}

fn operator_tree(add_command_plugins: fn(&mut bevy_app::App)) -> Vec<u8> {
    let mut app = host_app::make_host_app();
    app.add_plugins(CommandPlugin::<VanillaCommands>::new());
    add_command_plugins(&mut app);
    let mut server = PlayServer::start(app, &[(OPERATOR, 4)], 0);
    let (_, packets) = server.join(OPERATOR, "Op");
    packets
        .iter()
        .find_map(|packet| match packet {
            PacketPayload::Commands(bytes) => Some(bytes.to_vec()),
            _ => None,
        })
        .expect("the player receives its tree on joining")
}

#[test]
fn the_commands_packet_does_not_depend_on_the_order_of_the_command_plugins() {
    let vanilla_first = operator_tree(|app| {
        app.add_plugins((
            VanillaCommandsPlugin,
            ServerStateCommandsPlugin,
            AccessCommandsPlugin,
            LocateCommandPlugin,
        ));
    });
    let locate_first = operator_tree(|app| {
        app.add_plugins((
            LocateCommandPlugin,
            AccessCommandsPlugin,
            ServerStateCommandsPlugin,
            VanillaCommandsPlugin,
        ));
    });
    assert_eq!(vanilla_first, locate_first);
    let packets = [PacketPayload::Commands(vanilla_first.into())];
    assert_eq!(
        root_literals(&packets),
        [
            "execute",
            "gamemode",
            "teleport",
            "tp",
            "locate",
            "summon",
            "kill",
            "damage",
            "attribute",
            "data",
            "time",
            "ban",
            "pardon",
            "banlist",
            "op",
            "deop",
            "list",
            "whitelist",
            "fill",
            "forceload",
            "gamerule",
            "weather",
            "tick",
            "environmentattribute"
        ]
    );
}
