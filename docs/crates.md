# Crate map

This file is generated from the `description` of each crate under `crates/` and
`tools/`, grouped by layer. Do not edit it. Run `cargo run -p xtask -- crate-map` to regenerate it.

Read this file before you write a helper or a value type.
Use the crate that owns the item. Do not write a second copy.

## base

### molang

- `mcrs_molang`: Molang compiler and its compiled form, independent of any game host
- `mcrs_molang_gpu`: Classifier of Molang expressions for the GPU, the pure program and its WGSL text
- `mcrs_molang_vm`: Scalar evaluator of the programs that the Molang compiler makes

### resource

- `mcrs_minecraft_resource`: Resource locations, resource keys, tag keys and registry keys
- `mcrs_minecraft_resource_id`: Registry ids, tag ids and their resolution from names and back

### Other

- `mcrs_minecraft_numeric`: Bit-exact numeric operations and panic-free helpers: integer and NonZero division, comparisons, powers, interpolation, checked Vec removal and sorted Vec edits
- `mcrs_minecraft_random`: The Random trait, the legacy and Xoroshiro generators, position seeds, shuffle, the worldgen random splitters and the biome zoom
- `mcrs_minecraft_trig`: Bit-exact trigonometry: the sine tables and their three index paths, the arctangent and angle wrap
- `mcrs_voxel`: Owns the block, section, local and column positions, the block box and the block state id of a voxel world; the chunk position type is ColumnPos

## wire

### login

- `mcrs_minecraft_login_rsa`: The key exchange of the RSA login form: the secret and challenge encryption and the session server hash
- `mcrs_minecraft_login_x25519`: The key exchange of the X25519 login form: key agreement, derivation, signature and authentication digest

### nbt

- `mcrs_minecraft_nbt`: NBT tags and the Nbt type, their big-endian binary read and write, their wire codecs and the read budget
- `mcrs_minecraft_nbt_path`: An NBT path read from text, and its selection, get-or-create and set on NBT tags
- `mcrs_minecraft_nbt_serde`: The serde format of NBT over the binary form and the tag tree, the gzip files and serde values on the wire

### text

- `mcrs_minecraft_text`: Text components: content, style, click and hover events, JSON and NBT codecs
- `mcrs_minecraft_text_flatten`: A text component flattened to styled runs and to plain text

### wire

- `mcrs_minecraft_wire`: Encode and decode traits, variable-length integers, hex digits and primitive codecs for the Minecraft: Java Edition protocol
- `mcrs_minecraft_wire_macros`: Derive macros for the codec traits of mcrs_minecraft_wire

### Other

- `mcrs_minecraft_cipher`: The AES-128 CFB8 stream cipher of the connection and the key and initial vector of one direction
- `mcrs_minecraft_codec`: Serde helpers for the data pack and NBT: bounded numbers, compact lists, colours, flags, lenient readers, object-only values, values of either of two forms and the default checks
- `mcrs_minecraft_core`: Directions and axes, cave surfaces, rotation and mirror, heightmap names, the difficulty and its settings, codec helpers such as is_default, and the game version
- `mcrs_minecraft_fixtures`: Oracle fixtures by name, checked against the corpus version
- `mcrs_minecraft_key_exchange`: The login key exchange of both forms on the server and the client side: the key pairs, the exchanges and the cipher keys they establish
- `mcrs_minecraft_lang`: A language file of the game: translation patterns by key, and the strict parser of their placeholders
- `mcrs_minecraft_move_report`: The movement that a client reports: the values of the serverbound movement packets
- `mcrs_minecraft_profile`: Game profiles, their properties and the resolvable profile of a player head
- `mcrs_minecraft_protocol`: Protocol library for Minecraft: Java Edition without game data: framing, compression, the packets of the handshake, status, login and configuration states, the play-state control packets and the names of every packet table
- `mcrs_minecraft_skin_textures`: The skin URL and the arm model that the textures property of a game profile names
- `mcrs_minecraft_snbt`: The read and the write of stringified NBT as the game reads and writes it
- `mcrs_minecraft_voxel_shape`: Voxel shapes of blocks: boxes, face occlusion masks and an interning registry

## network

### network

- `mcrs_minecraft_network`: The connection core of Minecraft: Java Edition: the packet stream with its cipher and compression, the inbound and outbound queues, the shared frames, the writer wakes and the client login
- `mcrs_minecraft_network_server`: The server listener of Minecraft: Java Edition: the accept loops over TCP and WebTransport, the intent, the status response, the PROXY header, the LAN announcement, the forwarding secret and the play pings

### Other

- `mcrs_minecraft_move_validate`: The movement checks without a world: one serverbound packet, and the stream of one connection
- `mcrs_minecraft_session`: The two calls to the session server of the online login: the requests, the classification of the answers and the blocking call

## data

### biome

- `mcrs_minecraft_biome`: Biomes, climate parameters and biome sources
- `mcrs_minecraft_biome_file`: The biome file as data packs write it, its built-in draft, and the columns it is stored as

### block

- `mcrs_minecraft_block`: Block and fluid definitions, block tags, map colours and the side height of a wall side
- `mcrs_minecraft_block_entity`: Block entities in the typed shape the save, the chunk packet and the anvil reader share
- `mcrs_minecraft_block_key`: The keys of the block, fluid and block entity registries and of their tags
- `mcrs_minecraft_block_predicate`: Block states, block predicates and block state providers as data packs write them

### chunk

- `mcrs_minecraft_chunk`: Chunk storage: PalettedContainer, voxel palettes, section light storage and nibbles, column heights, and the chunk status keys
- `mcrs_minecraft_chunk_key`: The keys of the chunk status registry

### client

- `mcrs_minecraft_client_column`: The column of a Minecraft client: the decode of a chunk packet into sections, light and signs, and the changes that later packets apply
- `mcrs_minecraft_client_jar`: Locates, downloads and unpacks the vanilla client jar

### dimension

- `mcrs_minecraft_dimension`: The dimension and dimension type registry values
- `mcrs_minecraft_dimension_environment`: Dimension types and the environment attribute layers of a dimension
- `mcrs_minecraft_dimension_key`: The keys of the dimension, dimension type and chunk generator registries

### enchantment

- `mcrs_minecraft_enchantment`: The enchantment file, its cost and its level-based values
- `mcrs_minecraft_enchantment_key`: The keys of the enchantment registries

### entity

- `mcrs_minecraft_entity`: The value types of the entity domain registries
- `mcrs_minecraft_entity_attribute`: The attribute instances of an entity: the set of instances, their edits and changes, the saved form and the wire snapshot
- `mcrs_minecraft_entity_data_key`: The keys of the entity variant, damage type, villager and spawn condition type registries
- `mcrs_minecraft_entity_key`: The keys of an entity without the physics kernel: its id, its UUID as its order key, the sources of a new UUID, its keyed random stream and the tile that holds it
- `mcrs_minecraft_entity_kind`: The kinds of the entity types and the values of an entity type
- `mcrs_minecraft_entity_type_key`: The keys of the entity type registry and of its tags

### environment

- `mcrs_minecraft_environment`: Environment timelines and world clocks
- `mcrs_minecraft_environment_attribute`: Environment attributes, their values and their modifiers
- `mcrs_minecraft_environment_key`: The keys of the timeline, world clock, activity and environment attribute registries
- `mcrs_minecraft_environment_modifier`: The arithmetic of the environment attribute modifiers on plain values: the modifier ids, ranges, numeric reads and colour channels

### game

- `mcrs_minecraft_game_mode`: The game modes of a player, their names and their wire forms, and the abilities that a game mode gives
- `mcrs_minecraft_game_registries`: The vanilla registry declarations and their loader: chat types, villager trades, world presets, test instances, enchantment providers and their keys
- `mcrs_minecraft_game_rule`: Game rules, their categories, value types, defaults and bounds
- `mcrs_minecraft_game_rule_key`: The keys of the game rule registry

### item

- `mcrs_minecraft_item`: Item definitions and the item table, and the item values that text, dialogs and hover events carry
- `mcrs_minecraft_item_component_key`: The keys of the dialog, consume effect, instrument, painting variant, trim and component predicate registries
- `mcrs_minecraft_item_equipment`: The slot of a worn item and the views of its equippable and piercing weapon components
- `mcrs_minecraft_item_key`: The keys of the item registry and of its tags
- `mcrs_minecraft_item_predicate`: The item predicate and the data component predicates, baked from their saved form and matched against an item stack
- `mcrs_minecraft_item_registries`: The item table load from the registries: item definition files, the registry names an item names and the loaded item table
- `mcrs_minecraft_item_shape`: The shape of each item component type as data, and the check of a wire value by its shape
- `mcrs_minecraft_item_shape_codec`: The saved and the wire codecs of an item component value, read and written by its shape
- `mcrs_minecraft_item_stack`: The kind, count, patch and prototype of an item stack, and the typed views of its components
- `mcrs_minecraft_item_stack_hash`: The hash of an item stack and of each item component, and the match of a hashed stack
- `mcrs_minecraft_item_stack_saved`: The saved form of an item stack and of each item component
- `mcrs_minecraft_item_stack_wire`: The wire forms of an item stack: the stack, the stack with its length and the hashed stack
- `mcrs_minecraft_item_table`: The prototype of each item kind and the effective components of an item stack, and the default component history of each protocol

### particle

- `mcrs_minecraft_particle`: Particle types and their options as data packs and attributes write them
- `mcrs_minecraft_particle_key`: The keys of the particle type and position source type registries

### predicate

- `mcrs_minecraft_predicate`: The keys of the entity predicate and statistic registries, the view of the entities that a predicate reads, and the entity, damage and distance predicates
- `mcrs_minecraft_predicate_key`: The keys of the entity sub-predicate type, stat type and custom stat registries

### protocol

- `mcrs_minecraft_protocol_clientbound`: The clientbound play-state packets of Minecraft: Java Edition with their packet table: chunks, light, recipes, advancements, trades and chat
- `mcrs_minecraft_protocol_field`: The field types that the play-state packets of Minecraft: Java Edition share: entity metadata, hands, motion encodings and player data
- `mcrs_minecraft_protocol_layout`: The byte layout of each packet of a protocol schema of Minecraft: Java Edition as constant tables, a walker that checks a packet body against its layout, and the head sizes of the packets that a translation walk reads
- `mcrs_minecraft_protocol_serverbound`: The serverbound play-state packets of Minecraft: Java Edition and their packet table
- `mcrs_minecraft_protocol_translation`: Hop selection for Minecraft: Java Edition protocol translation: one variant per compiled hop and the frame transform that dispatches to it
- `mcrs_minecraft_protocol_translation_771`: The translation hop between protocol 772 and protocol 771 of Minecraft: Java Edition: the rules of each changed packet in both directions, configuration, chunks, entities, particles, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_772`: The translation hop between protocol 773 and protocol 772 of Minecraft: Java Edition: the rules of each changed packet in both directions, the code of conduct, substitutes, entity data, the mannequin as an NPC, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_773`: The translation hop between protocol 774 and protocol 773 of Minecraft: Java Edition: the rules of each changed packet in both directions, configuration, environment attributes, entities, mount screens, world border, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_774`: The translation hop between protocol 775 and protocol 774 of Minecraft: Java Edition: the rules of each changed packet in both directions, configuration, chunks, time, commands, entities, particles, interaction, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_775`: The translation hop between protocol 776 and protocol 775 of Minecraft: Java Edition: the rules of each changed packet in both directions, login, configuration, chunks, commands, entities, particles, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_776`: The translation hop between protocol 777 and protocol 776 of Minecraft: Java Edition: the rules of each changed packet in both directions, configuration, chunks, commands, entities, particles, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_777`: The translation hop between protocol 778 and protocol 777 of Minecraft: Java Edition: the rules of each changed packet in both directions, chunks, configuration, item stacks and the data of the hop
- `mcrs_minecraft_protocol_translation_core`: The engine of the translation between the protocol schemas of Minecraft: Java Edition: schema identity, id remaps, translation plans, the sink and its budget and the session state
- `mcrs_minecraft_protocol_translation_rules`: The shared translation rules of Minecraft: Java Edition hops: award stats, block entities, block state rules, command trees, container click claims, entity data, hashed component claims, key substitutes, object text content, particles, saved entries, chunk sections, sound holders, tag joins and the item stack walks

### recipe

- `mcrs_minecraft_recipe`: The ingredient of a recipe
- `mcrs_minecraft_recipe_key`: The keys of the recipe registries

### registries

- `mcrs_minecraft_registries`: The Registries store: registry tables, tags, declarations, diagnostics, and the loader and wire forms of a registry snapshot
- `mcrs_minecraft_registries_derive`: The registry_value attribute and the Resolve derive of mcrs_minecraft_registries

### registry

- `mcrs_minecraft_registry_catalog`: The STATIC_REGISTRIES table: the entry locations of every static registry
- `mcrs_minecraft_registry_fixtures`: The vanilla registries, the block and item corpus, the corpus biomes and the pack loaders that tests share, loaded once from the installed data pack
- `mcrs_minecraft_registry_load`: The data pack input of the registries builder: routes pack files to registries and resolves tag files
- `mcrs_minecraft_registry_receive`: The network input of the registries builder: the registry data and tags that a server sends

### sound

- `mcrs_minecraft_sound`: Sound events, sound categories and sound positions
- `mcrs_minecraft_sound_key`: The keys of the sound event registry and the block sound set registry

### value

- `mcrs_minecraft_value_provider`: Int, float and height providers and their codecs
- `mcrs_minecraft_value_provider_key`: The keys of the int, float and height provider type registries

### volume

- `mcrs_minecraft_volume`: One block access API over every store of world data: bounds, per-section access, section handles and cursors
- `mcrs_minecraft_volume_paletted`: Block volumes over paletted section containers: the paletted section views, a shared snapshot and a sparse writable store

### worldgen

- `mcrs_minecraft_worldgen_blueprint`: The notation that writes a structure template in code
- `mcrs_minecraft_worldgen_builtin`: The worldgen registry entries the game and the beta preset define, built by code
- `mcrs_minecraft_worldgen_carver`: Cave and canyon carvers
- `mcrs_minecraft_worldgen_density`: Density functions and their evaluator
- `mcrs_minecraft_worldgen_density_function`: The data pack model of a density function and of the noise settings
- `mcrs_minecraft_worldgen_density_jit`: The JIT kernels of the density evaluator: the cell kernel, the block kernel and their scratch
- `mcrs_minecraft_worldgen_density_jit_emit`: The Cranelift lowering of the density evaluator: the emitter that turns a program into machine code
- `mcrs_minecraft_worldgen_density_router`: The noise router: its build from the noise settings, the cell bounds, the cell lattice and the column bound
- `mcrs_minecraft_worldgen_feature`: Configured and placed features: placement modifiers, tree placers, rule tests, template pools and structure templates; the generators are in worldgen_feature_place, worldgen_tree_place, worldgen_underground_place and worldgen_vegetation_place
- `mcrs_minecraft_worldgen_fixtures`: The shipped asset corpus and the oracle dumps, read for tests
- `mcrs_minecraft_worldgen_key`: The keys of the biome, carver, placed feature, structure and noise settings registries
- `mcrs_minecraft_worldgen_structure`: Structures, structure sets, template pools, jigsaw assembly and structure placement
- `mcrs_minecraft_worldgen_surface`: Surface rules: the material rule compiler and evaluator

### Other

- `mcrs_atomic_file`: Atomic file replacement: write a temporary file beside the target, sync it and rename it, and sync a directory
- `mcrs_minecraft_anvil`: Anvil chunk records: parse_chunk, write_chunk, the stored column, and the saved ticks, structure starts and retrogen data
- `mcrs_minecraft_attribute_key`: The attribute vocabulary of an entity: the attribute keys, their definitions, their modifier operations and the fold of a base value and its modifiers
- `mcrs_minecraft_boss_bar`: The parts of a boss bar: id, name, progress, look and flags, with the wire codecs of the look and the flags
- `mcrs_minecraft_command_tree`: The nodes of the command tree that the commands packet carries
- `mcrs_minecraft_container_click`: The content of a container click as a plain value: the click kind, the button and the clicked menu entry, with its wire codec
- `mcrs_minecraft_datapack`: The stack of data packs or resource packs: pack selection, pack.mcmeta, overlays, filters and the files each pack contributes
- `mcrs_minecraft_heightmap`: The four column heightmaps, the block state predicates they test, and the descent that builds them
- `mcrs_minecraft_instrument`: The value of the instrument registry: its sound event, use duration, range, description and durability damage.
- `mcrs_minecraft_keys`: Names of the vanilla registries no crate keys by a type, and the entries of those with a typed reader
- `mcrs_minecraft_location_predicate`: The location, block, fluid and light predicates, the world view that they read, and the smoke table
- `mcrs_minecraft_loot`: The identities and the keys of the loot registries, and the context key set
- `mcrs_minecraft_map_decoration`: The keys of the map decoration type registry
- `mcrs_minecraft_menu_key`: The keys of the menu registry
- `mcrs_minecraft_mob_effect_key`: The keys of the mob effect registry
- `mcrs_minecraft_model_file`: Block model files, block state files and the face bake of a resource pack, with no Bevy
- `mcrs_minecraft_noise`: Perlin, simplex, normal and blended noise and the interval and grid types they sample over
- `mcrs_minecraft_pack_file`: Files of an entity pack: lenient JSON, the client entity file, load diagnostics and the compile of Molang fields
- `mcrs_minecraft_pose`: The pose of an entity with its wire codec, and the dimensions of a player in each pose
- `mcrs_minecraft_potion`: The keys of the potion registry and of its tags, and the effects of each potion
- `mcrs_minecraft_region_file`: Anvil region files: a container of compressed records, RegionFile, and the record payload, compression and writes
- `mcrs_minecraft_resource_pack`: The files of a resource pack, its PNG decoder and the missing texture, with no Bevy
- `mcrs_minecraft_save`: The files of a world save other than its regions: the level, its world generation settings and each player's file
- `mcrs_minecraft_scheduled_tick`: Scheduled block and fluid ticks: tick kinds, urgency, pending ticks and the scheduling view over a volume
- `mcrs_minecraft_static_registry`: The StaticEntry trait and the helpers that number the entries of a static registry by protocol id
- `mcrs_minecraft_structure_piece`: The saved form of a structure piece: the piece tags of the chunk record, their registry of piece types and its keys
- `mcrs_minecraft_team`: The collision rule, the name tag visibility, the options and the settings of a team, and the team packet action, with their wire codecs
- `mcrs_minecraft_trim`: The values of the trim material and trim pattern registries
- `mcrs_minecraft_variant_file`: The loaded files of the mob variant registries with spawn conditions and their spawn selectors
- `mcrs_minecraft_world_preset`: The world presets and the dimension list: dimension entries, chunk generators and the world preset keys

## rules

### block

- `mcrs_minecraft_block_behaviour`: What the block simulation asks of a block: the behaviour of a block, the facts of a block state and the world aspects that a behaviour reads and writes
- `mcrs_minecraft_block_break`: The survival dig kernel: the rate of one tick, the progress sum, the crack stage and what a finish action does
- `mcrs_minecraft_block_support`: Block support: the support predicates of the block definitions, baked and evaluated, the shape function that removes a block without support, and the connections of fences, panes, bars, walls and gates

### chat

- `mcrs_minecraft_chat_client`: The client chat screen without rendering: the input box, the history, client-side command suggestions, hint lines and the chat log
- `mcrs_minecraft_chat_message`: The outgoing line of a Minecraft chat without a screen: the limit, the normal form, the signing and the way a chat screen closes

### client

- `mcrs_minecraft_client_options`: The options a user sets on the client, with their ranges and their JSON form
- `mcrs_minecraft_client_widget`: The widgets of the client GUI without rendering: rectangles, layout, pointer and keyboard input, focus and widget state

### collision

- `mcrs_minecraft_collision_query`: How a kernel reads the bodies of a world, and the queries and the move resolution over blocks and bodies
- `mcrs_minecraft_collision_shape`: Boxes, voxel shapes, colliders and the collision table of the block states
- `mcrs_minecraft_collision_table`: Builds the collision table of the physics kernel from the block definitions and the block tags
- `mcrs_minecraft_collision_world`: How a kernel reads the blocks of a world, and the queries that read only blocks

### command

- `mcrs_command`: Parses a command line against a command graph, gives suggestions and runs the stages of a parse, without allocation on the parse
- `mcrs_command_graph`: A command graph with typed argument handles, its builder and its usage text, generic over the arguments, the requirement and the handler
- `mcrs_command_reader`: The string reader of a command line, its numbers and the built-in arguments
- `mcrs_command_syntax`: The spans, the syntax errors and the suggestion list of a command line
- `mcrs_minecraft_command`: The command source, permissions, identifiers, and the error text the vanilla argument families share, and the command packets of a player
- `mcrs_minecraft_command_argument`: The resource, keyword, player name and time arguments
- `mcrs_minecraft_command_argument_vanilla`: The vanilla argument set, its errors, its parsers on the wire and the client command tree
- `mcrs_minecraft_command_coordinate`: The coordinate, rotation and swizzle arguments of a command line, and the values they resolve to
- `mcrs_minecraft_command_registry`: The registries and the block table that a host lends to the command arguments

### creative

- `mcrs_minecraft_creative_content`: The tab lists and the search list of the creative screen, built from the creative report and the session
- `mcrs_minecraft_creative_geometry`: The geometry of the creative inventory screen as data: the window, the tabs, the scroll bar and the entry under the pointer
- `mcrs_minecraft_creative_report`: The creative report: the stacks of each items tab of the creative screen and the feature flags of each item

### entity

- `mcrs_minecraft_entity_animation`: Entity animation on the CPU: clips, keyframes, the play list of a client entity, its scripts and the bone pose of a frame
- `mcrs_minecraft_entity_geometry`: Entity geometry files of the Bedrock format: reading, validating and baking to a static model
- `mcrs_minecraft_entity_model`: The baked entity model and the GPU model records
- `mcrs_minecraft_entity_tick`: The move procedure, the travel step, the block effects and the tick of an entity that is not a player
- `mcrs_minecraft_entity_visual`: The state of an entity that a client tracks: placement and interpolation, age, head and body yaw, walk, hurt and death, entity data, equipment and pose ticks, and the tick that advances them
- `mcrs_minecraft_entity_visual_frame`: The values of one frame of an entity and the state that only a drawing host holds: light, bed, tick velocity and name tag

### gui

- `mcrs_minecraft_gui_geometry`: The integer geometry of the client GUI: points, rectangles, extents, alignment and the standard sizes
- `mcrs_minecraft_gui_layout`: The layout of the client GUI: cells, padding, frames, stacks, grids, the header-content-footer screen and text extents

### inventory

- `mcrs_minecraft_inventory_click`: The operations of a Java Edition menu click: pick up, quick move, swap with a hotbar key, clone, throw, drag and pick up all
- `mcrs_minecraft_inventory_client_view`: The state id of a menu and the server's view of the stacks that the client holds
- `mcrs_minecraft_inventory_drag`: The values of a menu drag: its kind, its stage, the split of the carried stack and the preview of one slot
- `mcrs_minecraft_inventory_file`: The stacks of a player and its selected slot, read from and written to the player file
- `mcrs_minecraft_inventory_menu`: The menu layout as a plain value: entries, quick-move routes, pick up all and drag permits
- `mcrs_minecraft_inventory_player`: The slots of a player: their indices, slot limits and filters, and the insert rule
- `mcrs_minecraft_inventory_transaction`: The planner of an atomic inventory request: split, merge, swap and drop over slots, applied in full or rejected with a reason

### item

- `mcrs_minecraft_item_entity`: The rules of an item entity: its counters, its start values, its pickup and its merge
- `mcrs_minecraft_item_tooltip`: The parts of an item tooltip as text values, from an item stack, the item table, the enchantment tooltips baked from the registries and the inputs the caller fills

### light

- `mcrs_minecraft_light_color`: Light colours of block states and the light a held item emits
- `mcrs_minecraft_light_engine`: Block and sky light propagation over sections, without Bevy

### loot

- `mcrs_minecraft_loot_condition`: The loot context, the condition nodes and their evaluation
- `mcrs_minecraft_loot_condition_bake`: The bake of the loot conditions and the named entries from the data pack
- `mcrs_minecraft_loot_table`: Loot table nodes and their evaluation into item stacks
- `mcrs_minecraft_loot_table_bake`: Bakes the loot tables of a data pack into the loot table nodes

### mob

- `mcrs_minecraft_mob_ai`: What a host gives the AI of a mob without Bevy: the AI trait, the turn with its tick count, seed and players, the full evaluation cadence, and the reads of the world and of the players by a goal
- `mcrs_minecraft_mob_control`: The per-tick controls of a mob without Bevy: the path follower, the move control, the jump control, the look control and the body rotation
- `mcrs_minecraft_mob_effect`: The status effects of a living entity without Bevy: the effect, the set of active effects, the add and merge, the tick, the removal, the saved form and the immunity of an entity type
- `mcrs_minecraft_mob_view`: What a mob control reads of a mob: the mob view with its flags, the intents of a goal and the control flags, without Bevy

### player

- `mcrs_minecraft_player_motion_state`: The motion state of a player and the teleport rule
- `mcrs_minecraft_player_tick`: The tick of a player, the pose selection and the observed velocity

### simulation

- `mcrs_minecraft_simulation`: Block simulation kernels: the step and update chain over a volume
- `mcrs_minecraft_simulation_queue`: Queues of the block simulation: scheduled ticks, block events and their ordering policies

### worldgen

- `mcrs_minecraft_worldgen`: The world generator: the worldgen registries, their loaders and the beardifier
- `mcrs_minecraft_worldgen_aquifer`: The aquifer: the fluid level and the fluid of a point, and the caches that serve a column
- `mcrs_minecraft_worldgen_feature_place`: The feature generators of the early decoration steps and of the feature types that no decoration step holds: lakes, geodes, spikes, icebergs and dungeons
- `mcrs_minecraft_worldgen_flat`: The flat generator: its settings and the column of its layers
- `mcrs_minecraft_worldgen_generator`: The column pipeline of the noise chunk generator: fill, surface, carvers, features, structures and the read out of the save
- `mcrs_minecraft_worldgen_seed_map`: What a world seed decides before a block exists: the biome at a position, the base height and the structure starts
- `mcrs_minecraft_worldgen_staging`: The staged columns of world generation: the filled snapshots, the deltas of a region run and the store that orders them
- `mcrs_minecraft_worldgen_structure_place`: What the hardcoded structure pieces write: the piece canvas, the per-family painters and the after-place hooks
- `mcrs_minecraft_worldgen_template_place`: The placement of a structure template and of the entities that a template makes
- `mcrs_minecraft_worldgen_terrain`: The terrain of a noise column: the fill, the column biomes, the surface, the carvers and the plan that compiles them
- `mcrs_minecraft_worldgen_tree_place`: The tree generator and the block state providers, tables and helpers that the feature generators share
- `mcrs_minecraft_worldgen_underground_place`: The feature generators of the underground decoration steps: ores, speleothems, springs, crevasses and terrain skins
- `mcrs_minecraft_worldgen_vegetation_place`: The feature generators of the vegetal decoration step: plants, patches, mushrooms, fungi, corals and growths

### Other

- `mcrs_minecraft_attack_cooldown`: The attack counter of a player and the charge it gives, shared by the server attack and the client
- `mcrs_minecraft_body_grid`: The grid of the bodies of a dimension and the push between entities
- `mcrs_minecraft_container_gesture`: The gesture state machine of a container screen without Bevy: press, drag, release, quick move and the double click, with the drag preview
- `mcrs_minecraft_damage`: The hit procedure of a living entity without Bevy: the damage cooldown, the reductions, the absorption, the health change, the start of the death, the hit record, the air supply
- `mcrs_minecraft_edit_box`: The edit box of the client GUI without rendering: text, cursor, selection, key input and the parts a renderer draws
- `mcrs_minecraft_experience`: The experience of a player without Bevy: the level, the progress and the total, and the points that a level needs, shared by the server and the client
- `mcrs_minecraft_falling_block`: The rules of a falling block: which blocks fall, the start, the tick and the landing
- `mcrs_minecraft_goals`: The goal machinery of a mob without Bevy: the goal selector with its control flags, the goal specs, keyed random values and the path track
- `mcrs_minecraft_menu_geometry`: The geometry of a menu screen as data: the window area, the entry areas and the entry under the pointer
- `mcrs_minecraft_motion_state`: The motion values of an entity that a host stores
- `mcrs_minecraft_move_predict`: The movement checks with a world: the prediction of each client tick of a player from the physics model
- `mcrs_minecraft_path`: The node and the path that a mob follows
- `mcrs_minecraft_pathfind`: Path type queries and ground node evaluation
- `mcrs_minecraft_random_tick`: Random tick draw of a world, with the tick scalars and the block update flags that the world storage shares with the block simulation
- `mcrs_minecraft_server_ticking`: The tick rate state of a server as the server and a client hold it: the rate, the frozen flag, the steps that remain, the decision that the world runs, and the set of the world ticks
- `mcrs_minecraft_swing`: Pure arm-swing cooldown window and status-effect duration scaling
- `mcrs_minecraft_widget_kernel`: The kernels of the client GUI widgets without rendering: sliders, tabs, lists, scrolling, captions, tooltip placement and key modifiers

## engine

### client

- `mcrs_minecraft_client_chat`: The chat of a Minecraft client without a window or a renderer: the log, the history, the command tree, the chat packets and the history file
- `mcrs_minecraft_client_column_cache`: The store of the loaded columns of a Minecraft client, the arrival and the settle passes of the chunk packets, and the light
- `mcrs_minecraft_client_connection`: The Bevy edge of a client connection: the client network plugin, the connection component, the join, the configuration hand-over and the end of a connection
- `mcrs_minecraft_client_entity`: The client entities that the server adds: the packets that add, move and change an entity, the network id of each entity, and the local steps of the items, falling blocks, TNT and orbs
- `mcrs_minecraft_client_local_player`: The systems that drive the local player of a Minecraft client: the walk, the block breaking, the load of a level and the attributes
- `mcrs_minecraft_client_local_world`: The world list and the state of the local server of a Minecraft client
- `mcrs_minecraft_client_mob_effect`: The status effects that a Minecraft client holds from the packets of the server: the held effects, the client duration, the darkness blend and the night vision strength
- `mcrs_minecraft_client_player`: The state of the local player of a Minecraft client that the packets of the server write, and the login that spawns the player
- `mcrs_minecraft_client_session`: The session of a Minecraft client with a server: the registries and the tables built from them, the dimension of the player, the view that the server sets, and the marker of the local player
- `mcrs_minecraft_client_world`: The world state of a Minecraft client without a window or a renderer: session registries, columns, the local player, game mode and chat
- `mcrs_minecraft_client_world_time`: The time of the world on a Minecraft client: the world clocks and the game time that the server sets, the weather levels, the ticking state of the server, and the pause of a local world

### command

- `mcrs_minecraft_command_context`: What a command handler reads: the command set and its frozen tree, the command context with its targets, the invocation, the running command and the command failure
- `mcrs_minecraft_command_effects`: What a command plugin adds to the app and what its handler does to the server: the registrar and the tree builder, the handler tables, the call, the command output and outbox, the effect queue, the operator broadcast and the world access of a handler
- `mcrs_minecraft_command_engine`: The command pass and its plugin: the queue of the command lines of the players, their parse, their run inside the tick of each dimension world, and the answers to suggestion requests

### engine

- `mcrs_engine_cell`: Worlds that tick in lockstep: owned input in, owned output out, each world placed inline or on a thread of its own
- `mcrs_engine_link`: The link between two parts of the engine: owned messages in, owned messages out, with the far end placed inline or on a thread of its own
- `mcrs_engine_muxer`: Fans the changes of a world out to its viewers: tiles and tile streams for entities, version streams for chunks, and bytes encoded once and shared
- `mcrs_engine_store`: The data layer: versioned chunks by key in an in-memory cache over a disk store that the game supplies, reached as a stage on a link
- `mcrs_engine_tile_delta`: The changes that enter the muxer and the codec that encodes them: tile deltas, entity events, tiers, tile blobs and the bytes of a viewer
- `mcrs_minecraft_engine_access`: The ban list and the whitelist of the server, their files and the messages that edit and enforce them
- `mcrs_minecraft_engine_block`: The block simulation of a dimension world: block updates, scheduled and random ticks, block break, digs and the mail of the block kernels
- `mcrs_minecraft_engine_block_update`: The block set request, the voxel update and the block drops
- `mcrs_minecraft_engine_bridge`: The session side of the network edge: the bridge between the connections and the host, sessions, disconnects, dimension inputs, latency and the online count
- `mcrs_minecraft_engine_bus`: The messages that a dimension writes for the edge: the outbound packets and their payload, the column changes and requests, the player views, the block action acknowledgements and the game time
- `mcrs_minecraft_engine_cells`: The dimension cells and the sub-app of a dimension: the cell tick, the cell mail, the sub-app builder, the entity id ranges, the roster, join placement, the chunk write settings and the autosave cadence
- `mcrs_minecraft_engine_channel`: The messages that cross between the host, the edge and a dimension: the dimension inputs and outputs, the command handoff, the dimension mail with its list edits, the join preparation and the player roster rows
- `mcrs_minecraft_engine_column_lifecycle`: The loading, the tickets, the simulation area, the light gate and the trace of a column
- `mcrs_minecraft_engine_column_streams`: The column streams of a dimension world: the column packets, the light codec, held light and hot tickets
- `mcrs_minecraft_engine_columns`: The column store of a dimension world: cold and stored columns, column production, column light, the scheduled ticks of the loaded columns and heightmap upkeep
- `mcrs_minecraft_engine_connection`: The Bevy edge of a server connection: the network plugin, the connection component, the pre-game event loop, the inbound rate, the status publisher and the bridge telemetry
- `mcrs_minecraft_engine_damage`: The hit pipeline of a dimension world in Bevy: the queue of hit requests, the sorted apply step, the counters of the health state and the damage type rules from the registry
- `mcrs_minecraft_engine_dimension`: The facts of one dimension that a system reads: the dimension components, the list of dimensions, the world seed and save, the game rules, the running dimensions in their vanilla order, the entity ids and births, and the labels and queues of the dimension sub-app
- `mcrs_minecraft_engine_dimensions`: The chunk generator of each dimension
- `mcrs_minecraft_engine_edge`: The muxer side of the network edge: the link to the muxer stage, dimension outputs and lifecycle, departures, entity replication and column views
- `mcrs_minecraft_engine_entity`: The components that the server and the client both hold for an entity: transform, rotation, velocity, the player marker, the riding relation and the dimension change request
- `mcrs_minecraft_engine_entity_data`: The kind of an entity type, the synced values of a still entity as Bevy components and the table that binds each value to its entry on the wire
- `mcrs_minecraft_engine_entity_motion`: The motion of the moving entities that are not living, such as items and falling blocks, as Bevy components: one parallel pass with the physics kernel
- `mcrs_minecraft_engine_entity_motion_replication`: The replication of the moving entities, such as mobs, items and falling blocks: their network ids and their tile events for the muxer
- `mcrs_minecraft_engine_entity_motion_state`: The motion of a moving entity as other crates read it and write it: the motion components, the body requests, the step outcome, the movers of a tick and the sets of the motion pass
- `mcrs_minecraft_engine_entity_visual`: The Bevy side of the entity state that a viewer draws: the tick plugin and its systems, which stop the entities that no player rides while the world does not run (without the world tick plugin of a client, the world always runs), the ticking area, the host entity and the camera mode
- `mcrs_minecraft_engine_generation`: The plugin point of a column generator: the column requests and answers of a dimension, its claim, the routing and the delivery systems, and the stored form of a generated column
- `mcrs_minecraft_engine_host`: The server-wide state of the host: the coordinator plugin, world state, the birth clock, and the host plugins of the game pause, the world clock, the server state and the op list
- `mcrs_minecraft_engine_inventory_click`: The driver of the Java click kernel over menu entities: the plan of a click against the open menu of a viewer and the drag of each menu
- `mcrs_minecraft_engine_inventory_menu`: Menus as entities of a viewer: layout, parts and buttons, with the commands that open and close them
- `mcrs_minecraft_engine_item`: Item stacks as entities: their components, their placement in slots or in the world, inventory requests and the equipped marker
- `mcrs_minecraft_engine_item_commit`: The commit of an inventory request: the check, the plan over the slot gates and the policy, the raw slot writes and the result
- `mcrs_minecraft_engine_item_request`: The values of an inventory request: its operations, its id, its kind, its purpose and the source that made it
- `mcrs_minecraft_engine_login`: The phases of a server session before play and at its end: status, login, configuration, keep-alive, the loopback operators and the shutdown
- `mcrs_minecraft_engine_mob`: The mob of a dimension world as other crates read it: the mob components, the mob index, the mob changes, the spawn request and the physics tables
- `mcrs_minecraft_engine_mob_ai`: The AI of the mobs of a dimension world: the AI state as components of the mob entity, and one system that observes, evaluates the goals, applies the intents and steers each mob in the same tick
- `mcrs_minecraft_engine_mob_attributes`: The attribute instances of the players and the mobs: the component and the apply system of their edits
- `mcrs_minecraft_engine_mob_effect`: The status effects of the living entities of a dimension world: the edit messages, the effect tick, the effect packets to the owner and the clear of a removed player
- `mcrs_minecraft_engine_packet_events`: The packet events and the dispatch table: the received packet event, its trigger, the packet dispatcher, the play table, the counts of each table and the malformed frame
- `mcrs_minecraft_engine_physics`: The entity pass of a dimension world in Bevy: the motion plugin, the mob spawn and the crowd damage over the entity components
- `mcrs_minecraft_engine_player`: The player plugin of a dimension world: movement, pose and the replication of a player
- `mcrs_minecraft_engine_player_death`: The health state of the players of a dimension world: each player gets its health, hit record and defence when it spawns
- `mcrs_minecraft_engine_player_flow`: How a player enters, leaves and changes a dimension world, with the persistence of its file and the saved snapshot that the transfer carries
- `mcrs_minecraft_engine_player_state`: The facts of a player that a crate reads without the player flow: the loaded client, the client facts, the input flags, the game mode, the teleport state, the body and the player file state
- `mcrs_minecraft_engine_player_swing`: The swing of a player: the request, the cooldown and the plugin that applies it
- `mcrs_minecraft_engine_registries`: The RegistryLoadPlugin: loads the registries and items from the pack files, walks the app to playing, and hands the snapshot to each dimension world
- `mcrs_minecraft_engine_section`: The storage of sections and columns, and the world views
- `mcrs_minecraft_engine_server`: The server assembly of the engine without vanilla behaviour: the core, the dimension worlds, the network plugin and the server loop
- `mcrs_minecraft_engine_session`: The session of a player, its chunk view and the area of interest
- `mcrs_minecraft_engine_shared`: The vocabulary that the host and the dimensions share: the inbound player messages, the player values, the op list, the persisted component registry, the background writer, the server edits with the world difficulty, and the encoded command trees
- `mcrs_minecraft_engine_slot_gate`: The slot gates and the slot policy of a holder: the limit and the take and place filters of each slot
- `mcrs_minecraft_engine_slots`: The slot table of a holder: its slots, the position of a slot, the message of a change, the selected slot and the relation that fills a slot
- `mcrs_minecraft_engine_tick`: The tick sets, the tick pace, the game pause and the birth clock
- `mcrs_minecraft_engine_world`: The dimension plugin, bundle and builders, and the server loop

### inventory

- `mcrs_minecraft_inventory_client`: The client edge of the player inventory: the inventory packets of the server applied to the item holders of the local player
- `mcrs_minecraft_inventory_input`: The inventory input of a client: the menu clicks, the creative clicks and the hand actions that a screen or a bot asks for
- `mcrs_minecraft_inventory_predict`: The clicks and the hand actions of the local player, predicted on the item holders of the client and sent to the server
- `mcrs_minecraft_inventory_server`: The input side of the player inventory: InventoryInput applied as requests, the container id of a menu and the view changes that a click claims
- `mcrs_minecraft_inventory_server_decode`: The stock decode of the inventory packets of a client into the message InventoryInput
- `mcrs_minecraft_inventory_server_sync`: The sync of the open menus of a player into the inventory packets of the server

### replication

- `mcrs_minecraft_replication`: The values of Minecraft entity replication that a dimension writes for the edge: player and mob reports, signals, spawn looks, attribute states, poses and the record encoder
- `mcrs_minecraft_replication_codec`: The edge side of Minecraft entity replication: the muxer codec for players and mobs, mob trackers, delta bases for moves, metadata bundles, hold sets, delivery, motion and the player list policy, as encoded packets

### Other

- `mcrs_minecraft_assets`: Data pack loading: JSON loaders, the registry access and the load state
- `mcrs_minecraft_player_holders`: The holders of a player, their vanilla slot policy and the restore of their stacks
- `mcrs_minecraft_region_disk`: The region disk layer: a column of the data layer as the anvil files under one dimension, with quarantine of damaged regions

## vanilla

### vanilla

- `mcrs_minecraft_vanilla_access`: The access lists of a dedicated server: the ban list and whitelist gate at login, their enforcement and files, and the commands ban, pardon, banlist, whitelist, op and deop
- `mcrs_minecraft_vanilla_attributes`: Vanilla sources of attribute modifiers on the players of a dimension world: the sprint state and creative mode
- `mcrs_minecraft_vanilla_block_drops`: Vanilla block drops: the loot table of a broken block rolls into item stacks
- `mcrs_minecraft_vanilla_block_place`: Vanilla block placing in the dimension worlds: a block item used on a block face places its block
- `mcrs_minecraft_vanilla_chat`: The chat handling of the server as a plugin that a user can replace
- `mcrs_minecraft_vanilla_command`: The vanilla commands execute, gamemode, teleport, summon, kill, damage, attribute, effect, data, fill and forceload, and the command effects they write
- `mcrs_minecraft_vanilla_command_set`: The vanilla command set and the views of the registries, the mobs and the blocks of a dimension that a vanilla command reads
- `mcrs_minecraft_vanilla_death`: Vanilla consequences of the death of a player: the drop of its inventory and of the stacks it holds, and the death message
- `mcrs_minecraft_vanilla_environment_damage`: Vanilla environmental damage in dimension worlds: player air supply and drowning
- `mcrs_minecraft_vanilla_falling_block`: The vanilla falling block: a requested fall moves with the motion pass and lands as a block or an item
- `mcrs_minecraft_vanilla_inventory`: The gameplay of the player inventory: the hand actions, the close and the drops
- `mcrs_minecraft_vanilla_inventory_persistence`: The persistence of the player inventory: the player file, the ender items, the carried stacks and the close at a departure
- `mcrs_minecraft_vanilla_item_entity`: The vanilla item entity: a dropped stack that moves with the motion pass, ages, merges and is picked up
- `mcrs_minecraft_vanilla_item_launch`: The launch of a vanilla item entity: how another crate asks for a dropped stack
- `mcrs_minecraft_vanilla_light`: Vanilla light wired into the dimension worlds: the block light table, the light engine driver of each dimension and the light updates sent to the players
- `mcrs_minecraft_vanilla_mob_ai`: The vanilla AI of passive mobs: float, panic, random stroll, look at a player and look around, the random position searches, the goal list of the farm animals, the AI of each mob type with goals, and the plugin that adds it to each dimension
- `mcrs_minecraft_vanilla_player_attack`: The melee attack of a player on an entity: the damage amount, the hit request from the attack packet and the knockback of the hit
- `mcrs_minecraft_vanilla_respawn`: Vanilla respawn of a dead player on its request, at the respawn position of the vanilla rules
- `mcrs_minecraft_vanilla_server_state`: The vanilla rules of the server-wide state: the rule advance_time, the count of the clear weather and the sprint report, and the commands time, gamerule, weather, tick and list
- `mcrs_minecraft_vanilla_swing`: Vanilla arm swings in the dimension worlds: punch, stab, and attack_animation item components
- `mcrs_minecraft_vanilla_worldgen`: The vanilla world generation plugins: the worldgen registries and template assets, the feature decoration of the noise generator and the rebuild of saved monuments
- `mcrs_minecraft_vanilla_worldgen_flat`: The plugin that generates the columns of each flat dimension
- `mcrs_minecraft_vanilla_worldgen_noise`: The noise chunk generator wired into the dimension worlds: the plans of each dimension, the column scheduler, the structure index and the locate command

### Other

- `mcrs_minecraft_server`: The vanilla server plugin group MinecraftServerPlugins: it adds the engine, the vanilla gameplay plugins and the commands to an app

## render

### entity

- `mcrs_minecraft_entity_gpu`: The GPU kernel of the entity renderer without Bevy
- `mcrs_minecraft_entity_library`: The entity pack, the library of GPU records that it gives and the pose program
- `mcrs_minecraft_entity_render`: The render world side of the entity renderer: the extract, the prepare and the passes that drive the entity GPU kernel, and the figure draw
- `mcrs_minecraft_entity_view`: The main world side of a drawn entity: its components, its slot, its skin, its views and the systems that write its input records

### gui

- `mcrs_minecraft_gui_atlas`: The GUI atlas of a resource pack stitched into one Bevy image
- `mcrs_minecraft_gui_item_icon`: Item icons in the GUI: the icon of a slot, the icon draw into a GUI layer, and the count and durability decorations
- `mcrs_minecraft_gui_menu`: The menu of a client GUI screen: its widgets, its input systems, its events and the layout of a widget screen
- `mcrs_minecraft_gui_menu_draw`: The draw of a client GUI menu: its widgets, scroll areas, tab bars and edit boxes as quads of the menu layer
- `mcrs_minecraft_gui_primitives`: The draw primitives of the GUI: text, sprites, tiled textures, outlined boxes and tooltips
- `mcrs_minecraft_gui_render`: The render side of the GUI: the batch of all layers, the GUI pass and its shader, the extract, the glint and the panorama spin
- `mcrs_minecraft_gui_scene`: The frame of the GUI: the layers of quads and item icons, the GUI size and pointer, the draw phases, the draw gates and the F3 chord state
- `mcrs_minecraft_gui_screen`: The screen stack of the client GUI: each open screen is an entity, with its order, the top marker, its Escape rule and the one Escape system

### item

- `mcrs_minecraft_item_icon`: The icon of an item stack as a value, and the GUI-posed shaded meshes of the item models it draws
- `mcrs_minecraft_item_model`: The item model definitions of a Minecraft resource pack, their evaluation for an item stack and the baked item models

### mesh

- `mcrs_minecraft_mesh`: Section meshing: greedy cube faces, fluids, block models and the buffer arena
- `mcrs_minecraft_mesh_block`: The tables of a block state that a model baker fills and the section mesher reads, and the light of a vertex
- `mcrs_minecraft_mesh_format`: The packed quad layout, the draw kinds and the groups that the section mesher writes and the terrain pass reads

### render

- `mcrs_minecraft_render`: Deferred terrain and sky renderer: a G-buffer, one fullscreen lighting pass and forward translucents, drawn in ordered world pass stages
- `mcrs_minecraft_render_controller`: Render controllers of a client entity: the layers, their geometry, texture and visible bones in a frame
- `mcrs_minecraft_render_deferred`: The targets of the deferred world frame, the depth pyramid and the lightmap that the world and entity passes read
- `mcrs_minecraft_render_format`: What a pass without Bevy shares with the world frame: the frame view, the target formats, the depth pyramid entry and two shader texts
- `mcrs_minecraft_render_frame`: The facts of one world frame that two or more render crates read
- `mcrs_minecraft_render_layout`: The generated GPU records of the world passes and the shader library that the world shaders import
- `mcrs_minecraft_render_panorama`: The title screen panorama pass: the spinning cube map and its blur
- `mcrs_minecraft_render_probe`: GPU pass timings, CPU stage timings, draw counters and GPU warm-up for the terrain renderer
- `mcrs_minecraft_render_sprites`: The terrain sprite atlases, the tint map, the sprite animations, the GPU word array and the upload staging
- `mcrs_minecraft_render_terrain`: The terrain store: the geometry arenas, the uploads, the section cull pass and the draw list

### Other

- `mcrs_minecraft_block_model`: Block models baked from a Minecraft resource pack: the model files and the block catalog
- `mcrs_minecraft_fog`: The fog parameters of one frame of the client: the fog colour and the fog distances
- `mcrs_minecraft_font`: The fonts, glyphs, text layout and client translations of a resource pack, on bevy_math without the Bevy app
- `mcrs_minecraft_light_render`: Coloured block light for the lighting pass: a paged light volume propagated on the GPU
- `mcrs_minecraft_resource_set`: The loaded Minecraft resource pack: its files, the sprite atlas, the colormaps and the geometry of the block entities

## app

### client

- `mcrs_minecraft_client`: Minecraft client: window, asset corpus, environment registries and the voxel renderer
- `mcrs_minecraft_client_camera`: The player camera of a Minecraft client: perspective, zoom, eye height and the third person distance
- `mcrs_minecraft_client_capture`: The capture tools of a Minecraft client: screenshots, the settle watch and the offscreen render target
- `mcrs_minecraft_client_control`: A local socket that reads the state of a Minecraft client and drives its input, one text line in and one JSON line out
- `mcrs_minecraft_client_dev`: The development tools of a Minecraft client: guards, census, traces, raster scale, scripted flight and frame captures
- `mcrs_minecraft_client_entity_view`: The entity and name view of a Minecraft client
- `mcrs_minecraft_client_headless`: The core plugins of a Minecraft client without a window or a renderer, and the headless client that runs them
- `mcrs_minecraft_client_light`: The coloured light of a Minecraft client: the light colour tables and the light volume fed from the loaded columns
- `mcrs_minecraft_client_local_server`: The local server of a Minecraft client: the integrated server thread for a singleplayer world and the world list on disk
- `mcrs_minecraft_client_options_file`: The options file of a Minecraft client: save the client options to disk after each change and at exit
- `mcrs_minecraft_client_scene_capture`: The scene capture of a Minecraft client: scene frames on request from a file, and the entities of a scene record
- `mcrs_minecraft_client_sky`: The sky of a Minecraft client: the sky environment of the dimension, its frame values, and the celestial and cloud textures
- `mcrs_minecraft_client_terrain`: The terrain stream of a Minecraft client

### gui

- `mcrs_minecraft_gui_chat`: The chat of a Minecraft client over a world: the log, the overlay, the chat screen and the command suggestions
- `mcrs_minecraft_gui_container`: The container screens of a Minecraft client: the survival inventory and the chest menus, their clicks, gestures, item tooltips and backgrounds
- `mcrs_minecraft_gui_creative`: The creative screen of a Minecraft client: its tabs, search, scroller, clicks and item tooltips
- `mcrs_minecraft_gui_debug`: The F3 debug screen of a Minecraft client, its overlay toggle, the chunk map and the light levels view
- `mcrs_minecraft_gui_figure`: The player figure of a Minecraft inventory screen: its entity, its pose and its projection into the GUI
- `mcrs_minecraft_gui_hud`: The HUD of a Minecraft client over a world: hotbar, crosshair, health, titles, boss bars and game mode switcher
- `mcrs_minecraft_gui_in_world`: The screens over a running world of a Minecraft client: the pause menu, the pause overlay and the death screen
- `mcrs_minecraft_gui_options`: The options screens of a Minecraft client: the options, video, accessibility, controls and mouse settings
- `mcrs_minecraft_gui_session`: The screens that follow the session of a Minecraft client: the title, the connection loss, the level loading and the message screens
- `mcrs_minecraft_gui_slots`: The stacks of the open menu, the slot icons and their draw gate of a client GUI
- `mcrs_minecraft_gui_worlds`: The world screens of a Minecraft client: the world list, the world creation, the deletion confirmation and the list error

### Other

- `mcrs_minecraft_console`: The server console: command lines from the standard input, run as the server, and their answers in the log in English
- `mcrs_minecraft_server_settings`: The settings of a server run that the MCRS_ environment variables set, read in one place

## tools

### client

- `mcrs_minecraft_client_fixtures`: A scripted game server on a TCP socket that the client tests join and read packets from
- `mcrs_minecraft_client_recorder`: Records the client ticks of a vanilla client behind a proxy to the vanilla server, one scripted experiment at a time
- `mcrs_minecraft_client_session_fixtures`: A Bevy test session of the client: the app with the plugins under test, a scripted login, packets from the server and a stone floor
- `mcrs_minecraft_client_ticks`: The text format of the client ticks that the client recorder writes and the physics parity tests read

### mob

- `mcrs_minecraft_mob_bench`: Runs the 50,000-pig scene on mcrs, vanilla or Horizon and measures ticks, CPU and pig motion
- `mcrs_minecraft_mob_fixtures`: Flat ground with an optional pond that the goal tests read as the world of a goal

### molang

- `mcrs_molang_corpus`: Extracts the Molang expressions of Bedrock packs and reports aggregate statistics
- `mcrs_molang_fixtures`: The query sets, the program generator and the environment switches that the tests of the Molang crates share

### probe

- `mcrs_minecraft_probe`: Runs one scenario file with scripted clients over TCP against a server and records what each client observes
- `mcrs_minecraft_probe_trace`: The scenario and the trace of a probe run, with the readers of the packets that a probe client observes

### worldgen

- `mcrs_minecraft_worldgen_corpus_fixtures`: The routers, the carver lists and the beta biome source that the tests of the terrain and the column generator build from the block corpus
- `mcrs_minecraft_worldgen_generator_fixtures`: The feature programs, the fill contexts, the structures and the consumer ladder for the tests of the column generator

### Other

- `mcrs_minecraft_block_entity_oracle`: The oracle artefacts and the shape table of the static block entities, for the parity test and the asset generator
- `mcrs_minecraft_engine_physics_fixtures`: The test scene that the entity pass tests and benches run on: a flat floor, walkers and items over the motion plugin
- `mcrs_minecraft_gui_fixtures`: A GUI test app with the screen and menu plugins and the corpus assets, and the key, click and frame helpers that the GUI tests drive it with
- `mcrs_minecraft_item_stack_fixtures`: The name tables, the component type list, the enchanted stack builder and the recorded golden cases that the item stack tests and benches share
- `mcrs_minecraft_keys_generator`: Writes the registry key sources from the stored reports, the registry definitions and the shape file
- `mcrs_minecraft_mcp`: An MCP server and command line that builds, starts, waits on and stops the mcrs server and client for agents
- `mcrs_minecraft_physics_fixtures`: The test world, the test blocks, the kernel fixture, the motion rows of the moving kinds, the listed bodies and the state of a recorded player tick for the physics tests and benches
- `mcrs_minecraft_player_file_fixtures`: The temporary world directory and the game profile that the player file tests share
- `mcrs_minecraft_render_fixtures`: The WESL resolver over named shader packages and the GPU device that the tests of the render crates share
- `mcrs_minecraft_reports`: The models of the stored reports: the registry report, the names report and the data pack listing
- `mcrs_minecraft_translation_generator`: Writes the remap tables and the Rust tables of the translation hops from the stored protocol translation schemas
- `mcrs_minecraft_update`: Regenerates the data pack corpus and the client jar descriptor from a Minecraft version
- `mcrs_schedule_fixtures`: The check that the systems of a Bevy schedule have no unordered conflicting pair, for the tests of the server and the client
- `mcrs_test_alloc`: A global allocator that counts the allocations of the calling thread, for tests
