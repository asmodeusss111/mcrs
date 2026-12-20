# RFD 57: Entity replication inside the dimension world

- Authors: andreypfau
- State: published
- Labels: engine, network, replication

This RFD moves entity replication from the host into the dimension world. Replication is the
work that tells each client which entities it sees and how they change. Read this RFD before you
change how an entity reaches a client, how a client sees other players, or what crosses
`DimOutput`.

The maintainer made the determinations in section "Maintainer determination". The author filled
in the details. The text marks each detail as a proposal of the author. The maintainer has
settled each open question of the earlier versions.

## Terms

- **Host**: the main app. It owns the connections, the sessions and the server-wide data.
- **Dimension world**: the sub-app that ticks one dimension. One dimension is one world.
- **Subject**: an entity that a client can see: a player, a mob, an item, a falling block.
- **Viewer**: a player whose client receives the packets of a subject.
- **Pair**: a viewer and a subject that the viewer sees.
- **Last-sent state**: the values of a subject that its viewers received last. It includes the
  position base. A delta move, a change of entity data and an attribute update compare with it.
- **Held columns**: the columns that a client holds, because the server sent them and the client
  did not forget them.

## Problem

1. **The host keeps a second world model.** The dimension world holds the truth of each entity.
   The host keeps a copy of positions, tiles, viewers and ranges in `Muxer` of
   `mcrs_engine_muxer`. The dimension world feeds that copy through an intermediate form: tile
   events, tile deltas and replication reports. The copy exists only to choose recipients
   outside the tick.
2. **Five lists of viewers.** The host holds a viewer in `Session` and `SessionPlacement`, in
   `EntityReplication`, in `Muxer.viewers`, in `EntityCodec.owners` with `HoldSet`, and in the
   entries of `PlayerList`. Five writers keep five copies of one fact.
3. **Seven copies of a player position.** `Transform` is the truth. `Replicated.tile`,
   `TileEvents` with `TileDeltas`, `EntityReplication`, `Muxer.homes` with `Muxer.tiles`,
   `EntityCodec.subjects` and one `DeltaBase` per tier hold copies. Only the last-sent value is a
   requirement of the protocol.
4. **Defaults that differ from the game, without a maintainer choice.** The build pairs players
   by a square of 4 tiles, caps the visible players at 200, sends far players at lower rates by
   tier, spends a byte budget per viewer, lists the 80 nearest players per dimension, sends the
   latency each 1200 ticks and drops mob moves for a slow connection. RFD 2 asks for a deliberate
   difference to come with options and a maintainer choice. No such choice is recorded. The
   numbers are estimates from a model of packet sizes, not measurements.
5. **Cells make the model necessary.** The host model merges the viewers of several cells of one
   dimension. The cut of cells removes that reason. After the cut, the host model only repeats
   what the dimension world knows.

## What is known

Each statement below is a read of the code at `origin/main`, commit `8de506f690`, unless the
row says something else.

| Fact | Value | Command |
|---|---|---|
| `mcrs_engine_muxer` | 2462 lines. `chunk_stream.rs` (147 lines) is a column stream, not entity replication | `wc -l crates/engine/core/mcrs_engine_muxer/src/*.rs` |
| `mcrs_engine_tile_delta` | 208 lines: tile delta, tier, tile blob, `ViewerId`, the trait `ReplicationCodec`. The column path also imports `ViewerId` | `wc -l`; `grep -rn ViewerId crates/engine/host/mcrs_minecraft_engine_edge/src/column_views.rs` |
| `mcrs_minecraft_replication` | 316 lines: the reports `ReplicationData`, `PlayerData`, `MobReport`; and `SpawnLook`, `MobSignal`, `AttributeState`, `PlayerEntries`, `Pose`, `record`, `wire_id`, which vanilla crates and tests import | `grep -rn 'mcrs_minecraft_replication::' crates` |
| `mcrs_minecraft_replication_codec` | 4810 lines, no Bevy. `entity_codec.rs` 1407, `mob_tracker.rs` 989, `mob_trackers.rs` 679, `player_list.rs` 530, `delta_base.rs` 326 | `wc -l`; `[dependencies]` of its `Cargo.toml` |
| Tab list, join and leave today | `EntityCodec` sends the profile entry before a player spawn, the roster, the latency and the join and leave messages. `TileEvents` and `Replicated` feed it. `AnnounceJoin` marks a login | `entity_codec.rs`; `publish_player_tiles.rs` |
| Host edge, entity part | `entity_replication.rs` 182, `muxer_plugin.rs` 56, `backlog.rs` 51. `muxer_stage.rs` 390 and `muxer_link.rs` 239 also carry columns | `wc -l crates/engine/host/mcrs_minecraft_engine_edge/src/*.rs` |
| Host edge, column part | `column_views.rs` 898 holds the held columns of each session. The batch acknowledgement arrives at the host | same |
| Dimension world, entity part | `tile_events.rs` 67, `replicated.rs` 17, `mob_news.rs` 111, `departures.rs` 54, `published_tile.rs` 12, `hold_unseen.rs` 23 | `wc -l` |
| Pairing of players | `VIEW_RADIUS = TileRadius::new(4, 0, 4)` | `grep -n VIEW_RADIUS crates/engine/host/mcrs_minecraft_engine_edge/src/entity_replication.rs` |
| Tiers, cap, budget | `REACH = [32, 64, 128]`, `CAP = 200`, `BUDGET = 32 * 1024 / 20`, intervals `[2, 4, 10, 20]` | `grep -n const crates/engine/core/mcrs_engine_muxer/src/planner.rs crates/engine/core/mcrs_engine_tile_delta/src/tier.rs` |
| Player list | `LISTED_CAP = 80`, `ENTRY_LINGER_TICKS = 600`, `LATENCY_INTERVAL_TICKS = 1200` | `grep -n const .../replication_codec/src/player_list.rs` |
| Throttle | `BEHIND_BYTES = 512 KiB`, `CLEAR_BYTES = 64 KiB` | `grep -n const .../edge/src/backlog.rs` |
| Kick of a stalled writer | 30 s above `STALLED_WRITER_BYTES`, or `MAX_UNSENT_BYTES` = 256 MiB | `grep -n 'STALLED\|MAX_UNSENT' crates/engine/host/mcrs_minecraft_engine_bridge/src/bridge.rs` |
| Entity bytes today | `PacketPayload::Replication` becomes `QueuedPacket::Records` and goes to `append_deferred` per connection, a separate lane. Only `Encoded` payloads reach `append_shared` and `SharedFrames` | `crates/engine/host/mcrs_minecraft_engine_bridge/src/bridge_queue.rs`, `bridge.rs` |
| The fence of a target | `SinglePlayer` checks the session and the epoch of the placement. `PlayerSet` checks neither | `bridge.rs`, the match on `PacketTarget` |
| Ids | Players take odd ids from the session. Other entities take even ids from a range that the host grants at the creation of a world and on request. `wire_id` truncates the id to 32 bits without a check | `network_id.rs`, `entity_ids.rs`, `sub_app_builder.rs`, `wire_id.rs` |
| `MotionHold` | The server freezes an entity without an id. The client uses the same marker to keep an entity out of the motion step | `grep -rn MotionHold crates` |
| View distance | `PlayerViewDistance` stores the request of the client, not clamped. No crate implements the property `entity-broadcast-range-percentage` | `chunk_view.rs`; `grep -rn broadcast crates` |

Facts about the game enter this RFD as rules of the specifications. A model wrote them, so they
describe the game and do not prove it. Before a step changes behaviour, an agent that did not
write the rule checks each rule that the step names against the game, with the tools of
`docs/spec/README.md`. The rules that this RFD uses:

- **TRK-RNG-001.** Let `r` be the client tracking range of the type in columns, and `r'` the
  largest of `r` and the ranges of the passengers. Let `p` be the server property
  `entity-broadcast-range-percentage`, 100 by default. Let `d` be the requested view distance of
  the viewer, clamped to `[2, server view distance]`. The range is
  `R = min(floor(p × 16 × r' / 100), 16 × d)`.
- **TRK-RNG-002.** A pair exists when the subject is not the own player, `Δx² + Δz² ≤ R²`, and
  the client holds the column of the subject.
- **TRK-RNG-003.** The server can check the conditions at times other than those of the game.
- **TRK-RNG-004.** The spawn bundle goes out only after the column reached the viewer.
- **TRK-SPN-001, TRK-SPN-002.** The spawn bundle carries the position base of the tracker. A
  viewer that pairs later gets the base, and the next update moves it from the base.
- **TRK-UPD-001 to TRK-UPD-017.** The updates of a subject from its last-sent state, and their
  order: signals before the update, the velocity of a hurt subject after it (DMG-NET-003,
  DMG-NET-004).
- **TRK-UPD-016.** A subject at rest sends a zero move and a position sync at fixed counts.
- **PLD-DTH-002, PLD-NET-005.** A dead player is removed from its viewers at death time 20. At a
  respawn, also in the same dimension, a viewer gets the removal first, then the spawn bundle with
  the same id.
- **IEN-NET-004.** The pickup of an item comes before its removal.

- **PLIST-SCP-001, PLIST-JOIN-001, PLIST-JOIN-002, PLIST-JOIN-004.** All players of the server
  are in the tab list of every client. The profile entry comes before the spawn, and a client
  drops a player subject whose profile entry did not arrive first.
- **PLIST-LAT-001.** The latency update has a period of 600 to 601 ticks, for all players at once.
- **PLIST-JOIN-001, PLIST-DEP-001.** Join and leave messages go to all players. At a leave, the
  entity removal comes before the profile removal.

These statements about the game are not rules yet and are not checked: the update interval of a
player subject; an entity that changes dimension gets a new id.
The step that depends on each one gets a rule first.

## Proposal

### Replication is a projection phase of the dimension tick

The tick of a dimension world ends with a projection phase. In that phase, one system pairs and
one system encodes. The bytes leave through `DimOutput`. The host does not hold a copy of an
entity.

AGENTS.md names this phase: "project derived state; encode packets in parallel per connection".
The old rule "the tick never reads the Muxer" goes with the Muxer.

### State on entities

Each value has one class and one owner. The classes come from the skill `bevy-ecs`.

| Component | On | Class | Owner | Proposal of the author |
|---|---|---|---|---|
| `Viewers` | a subject | materialized derived state of positions, view distances, held columns and visibility | the pairing system | a sorted small vector of viewer entities; the encode system reads the session and the epoch from the viewer |
| last-sent state | a subject | authoritative: what the clients of its viewers hold, the position base included | the encode system | one value for each subject, shared by all its viewers, as the game does |
| entity data entries | a subject | derived state, written by the crate that knows the type | vanilla or engine systems of that type | the wire-ready entries; the encode system compares them with the last-sent entries |
| `HiddenPlayer` | a player | authoritative | the death and respawn systems | exists today |
| placement epoch | a player | authoritative copy of a host fact, set once per arrival | the arrival of the player through `DimInput` | the epoch of the placement of the session in this world |
| `HeldColumns` | a player | authoritative: what the client holds | the system that sends columns | a set of column positions |
| view distance | a player | authoritative | the serverbound client settings | `PlayerViewDistance`, which exists |

The game keeps one last-sent state for each subject, not one for each pair. A new viewer gets
the spawn bundle from the position base, and the update of the same tick moves it from there, as
TRK-SPN-002 states. The tiers need one base per tier today; without tiers, one base is enough.

The entity data entries are the extension point for types. The engine has no vanilla behaviour,
so it cannot know an item stack or a block state. A vanilla crate writes the entries of its type
into the component. The encode system reads only the component.

### One pairing system

The pairing system applies TRK-RNG-001 and TRK-RNG-002 to every subject. Players, mobs and items
use one rule. The range comes from the type table of the specification. The system clamps the
view distance when it reads it, because `PlayerViewDistance` keeps the request. The percentage
is a field of the replication plugin, 100 by default, and the server settings fill it
(determination 12).

A hidden player pairs with no viewer. A player that respawns in the same world, or becomes
visible, starts its pairs again: each viewer gets the removal first and then the spawn bundle
with the same id (PLD-NET-005).

Work follows change, as AGENTS.md asks. TRK-RNG-003 lets the server check at other times. The
author proposes that the system checks a pair when one of these changes:

- the subject changes its position, which includes a move to another section;
- the viewer changes its position, or changes its view distance;
- the held columns of the viewer change;
- the visibility of a player changes;
- a subject spawns or despawns, or a viewer joins or leaves the world.

A move inside one section can bring a subject into range R, so the system does not wait for a
section change. For a subject that moved, it re-checks the viewers of the sections in range. For a
viewer that moved, it re-checks the subjects of the sections in range.

The system finds the candidates in an index of subjects by column. The index has one owner and
changes only when a subject changes column. The index is a resource of the dimension world.
`BodyGrid` of physics is not the index: physics rebuilds it each pass by 32-block tiles, and
pairing needs columns and changes only.

**Removal paths.**

- A subject that despawns: an observer on the removal of `Viewers` moves its viewers into the
  removal queue of the tick. The same observer moves the signals of the subject that come before
  its removal, such as a pickup or a death event, into that queue with the same viewers. The
  encode system then sends them before the removal, also when the subject despawned before the
  encode in the same tick. A death event (entity event 3) of a subject that the same tick removes
  is such a signal: it goes into the queue before the removal.
- A pair that ends: the pairing system puts the subject into the removal queue of the viewer.
  When a player becomes hidden, the subject stays in the world and the pair ends. The pairing
  system then also moves the signals of the subject that come before its removal, such as the
  death event 60 at death time 20, into the removal queue with that viewer. The encode system
  sends them before the removal, though the viewer is no longer in `Viewers`.
- A viewer that leaves the world: its client needs no removal. The viewer leaves by a despawn,
  so its components are gone before the pairing system runs. The despawn observer pushes the
  viewer and its section into the leave queue of the tick. The pairing system drains that queue
  before the encode system runs, in the same tick. For each entry, it reads the subjects of the
  index within `16 × server view distance` of the section, and drops the viewer from their
  `Viewers`. That distance bounds every `R` of TRK-RNG-001. A subject that moved out of that
  distance in the same tick is not missed: its own re-check drops each viewer entity that no
  longer exists.

### One encode system

The encode system runs in parallel over the subjects that are due and have at least one viewer
or a signal for the own player. A subject is due when it changed, has a signal, has a new
viewer, or reached the refresh count of
TRK-UPD-016. Due subjects at rest wait in a queue keyed by their next refresh tick, so the work
is in proportion to the due subjects, not to the population. For each subject, the system calls
the packet functions of `mcrs_minecraft_replication_codec` with borrowed components and the
last-sent state. The functions take `&` data and a caller's buffer. They hold no copy of ECS
data.

- **Encode once.** The update of a subject is encoded once and goes to all its viewers. The
  spawn bundle of a subject is encoded once in a tick, from the position base, and goes to all
  its new viewers.
- **Temporal facts.** Swings, hurt, death, pickup and entity events are messages in the
  dimension world. The encode system reads them and sends each to the viewers of its subject. A
  hurt (DMG-NET-001) and a swing also go to the own player where the specification says so. A
  subject with no viewer still sends them.
- **Own client.** The state of the own player for its own client keeps its separate path: pose
  entries, own attributes, health. It writes `OutboundPlayerPacket` once, not also an
  intermediate form.

**The order on one connection.** The author proposes this order for each viewer in a tick:

1. for a viewer that already held the subject before this tick, the signals that come before a
   removal or before the spawn of a drop: the damage event of a killing hit, death event, pickup
   (DMG-NET-003, PLD-DTH-002, IEN-NET-004). A viewer that is new to the subject in this tick gets
   no signal in step 1;
2. one removal packet for the subjects that the viewer lost;
3. the spawn bundle of each subject that is new to the viewer, in the order of its wire id;
4. for each subject in the order of its wire id:
   - for a viewer that already holds the subject: its signals, then its update, then the
     velocity of a hurt subject (TRK-UPD order, DMG-NET-003, DMG-NET-004);
   - for a new viewer: all signals of the tick, after the spawn of step 3, then the update, then the velocity of a hurt
     subject.

Step 3 comes before step 4 for all subjects. A drop of a dying subject then spawns after its
damage event and before its entity event 3, as DMG-NET-003 and PLD-DTH-001 require. A signal comes after the spawn of its own
subject, because a client drops a signal for an id that it does not hold.

The spawn bundle comes entirely from the last-sent state: the position base, the velocity, the
angles, the entity data and the attributes. The update of the tick then moves every viewer, new
or old, from that state to the current one, and the shared state advances once. A new viewer
therefore gets the same update as the old viewers. Without it, the base would advance past the
spawn of the new viewer, and its later relative moves would be wrong.

Three cases in one tick follow from this order:

- A subject that pairs and despawns in the same tick: the pairing system skips a despawned
  subject, so the new viewer gets no spawn bundle, no signal and no removal.
- A subject that a viewer loses and that despawns in the same tick: the viewer gets one removal
  of the id, not two.
- A subject that leaves and pairs again with the same viewer in the same tick, as at a respawn:
  the removal of step 2 comes first, then the spawn bundle of step 3.

Removal before spawn gives PLD-NET-005 for one id. The workers of the encode system write into
buffers of their own. The system sorts the results by this key and appends them to `DimOutput`.
The bytes then do not depend on threads.

### Bytes to the host

The entity bytes reach the host in one batch field of `ClientOutput` in `DimOutput`. The batch
has three vectors:

- **bytes**: one buffer with all encoded payloads of the tick;
- **recipients**: the session and placement epoch of each recipient, for all payloads;
- **spans**: for each payload, its offsets in the bytes and its offsets in the recipients.

The batch moves to the host. Nothing is shared between worlds: the batch carries offsets into one
moved buffer, not slices of a shared allocation. AGENTS.md forbids shared ownership. After the
host owns the buffer, it cuts the payloads from it. Each payload goes through `append_shared`, so
`SharedFrames` frames it once per compression threshold. It does not go through
`append_deferred`. The step that moves the entities deletes `PacketPayload::Replication`,
`QueuedPacket::Records` and `append_deferred`.

**The fence.** The dimension world stamps the epoch, not the host. Today the host stamps a packet
when the output arrives, from its current placement, so a late output of the old world gets the
new epoch. In this design, every player spawn that `DimInput` carries holds the current epoch:
the spawn at a login, the arrival after a dimension change (`Arrive`) and the return after a
failed change (`Return`). The dimension world stores it on the player. Every packet of a
dimension world with listed recipients carries the session and the stored epoch of each:

- a packet in the batch: the session and epoch of each recipient;
- an `OutboundPlayerPacket` in `ClientOutput.packets`, the own-client path included: its fields
  `session` and `epoch`, filled from the player;
- a packet for a set of players in `ClientOutput.packets`: a session and epoch for each
  recipient.

The bridge drops a recipient whose epoch is not the current epoch of its session. A late output
of the old world then cannot reach a client after its move, also when the new world gives the
same id to another entity. A packet with the dimension as its target keeps that target. The
bridge fences it by the placement: it goes only to the sessions that are placed in that
dimension now. The host stops stamping `DimOutput` packets. It still stamps its own packets, such
as the respawn packet and the column output of the host stage, from the current placement.

**The order of the parts.** For each `DimOutput`, the host writes `ClientOutput.packets` first,
then the batch, then routes the departures. After the column step, columns, block changes and
the own-client path come before the spawn bundles of the same tick, as TRK-RNG-004 asks. The batch of the old world is
written before a departure changes the epoch.

**Allocation.** The batch moves to the host, so a `Local` of the dimension world cannot keep it.
The workers of the encode system finish before the system builds the batch, so the lengths are
known. The worker buffers and the sort index live in a `Local` and keep their capacity between
ticks. After the sort, the system allocates each of the three vectors with the exact sum of the
worker lengths. The bound is at most three allocations per tick for all entity output, and none
in a tick with no entity output. It does not grow with subjects or viewers. AGENTS.md asks for no allocation in a steady tick. The maintainer grants this
batch as an exception (determination 10). The pull request that moves the entities carries the
bench, and its counting-allocator test asserts at most three allocations in a tick with entity
output and none in a tick without it.

### The host owns server-wide facts

The host owns the connections, the sessions, the latency and the tab list. A dimension world
reports the facts that only it knows through events in `DimOutput`. Each event has a cause:

| Event | Causes |
|---|---|
| a player entered the world | login, dimension change |
| a player left the world | disconnect, dimension change |
| a player changed its game mode | — |

The host sends a join message only for a login, and a leave message only for a disconnect. A
dimension change changes no entry of the tab list. A respawn in the same world is no event: no
entity leaves the world, and the visibility trigger of the pairing system covers it. The host applies game mode
changes to the tab list and sends them to all connections.

A client drops a player subject whose profile entry did not arrive first (PLIST-JOIN-004). On one
connection, the host writes the entry of a new player to every connection at the login, before it
forwards the first `DimOutput` that holds the spawn of that player (PLIST-JOIN-001). A new
connection gets the full list at its login, before its first `DimOutput` (PLIST-JOIN-002). At a
disconnect, the entity removal comes before the profile removal (PLIST-DEP-001). A connection is
one ordered stream, so the host controls both orders.

### Held columns are a player component

The fact "this client holds this column" lives in `HeldColumns` on the player in its dimension
world. The pairing system reads it there. The host does not keep it.

A column counts as held when the dimension world emits its packet into `DimOutput`. The spawn
bundle of a subject in that column comes later in the same ordered stream, so TRK-RNG-004 holds.
This needs the column sender and its pacing in the dimension world, with the batch
acknowledgement routed there as a serverbound packet. That move is the column pipeline work:
it sends the visible area once and holds only the simulated area. `HeldColumns` lands with it and
has one writer from its first commit. No mirror of the host copy is made.

Until then, pairing has no column condition. This is how the build pairs today. TRK-DEV-004 then
keeps only this part, and the column step deletes it.

### Ids

- **Player ids.** The host gives each player its id from the session. The id stays the same
  across a respawn and a dimension change.
- **Other ids.** Each dimension world keeps its own counter over the even ids in `[2, 2^31)`.
  At the end, the counter wraps to 2 and skips the ids that are live in `NetworkIds`. Id 0 is
  never given. The counter is a resource `EntityIdCounter` of `mcrs_minecraft_engine_dimension`;
  it replaces `CellEntityIds`. The host grants nothing, so the grant, `EntityIdRanges` and the
  request through `DimOutput` go. A world never waits for an id.
- **No global id.** `GlobalEntityId` and its observer `assign_global_entity_id` draw from the
  same ranges and no system reads them. They go. An id names an entity only inside its world.
- **`MotionHold`.** The server stops using `MotionHold` for ids. The client keeps the marker for
  its own motion step (determination 14).
- **Equal ids in two worlds.** Two worlds can give the same id. The client sees one dimension
  behind the epoch fence, so this is safe for the protocol. A log or a message across worlds names
  a dimension and an id.
- **Width.** An id fits the 32-bit wire id. The counter checks the width, and `wire_id` returns
  an error instead of a truncation. A player id is `2s + 1` of the session `s`, so the host
  session counter covers `[1, 2^30)`. At the end it wraps to 1 and skips the live sessions, as
  the id counter does. `player_network_id` does not truncate. No login limit for the lifetime of
  the server follows.
- **Serverbound ids.** `NetworkIds` maps a wire id to an entity inside the dimension world. It
  stays.

This is determination 11.

### Dimension change

A dimension change keeps the id of the player and the order fence:

1. The old world despawns the player. Its viewers get a removal. The old world reports the
   departure in `DimOutput`.
2. The host writes all bytes of the old world for that connection, then the respawn packet. The
   epoch of the placement changes.
3. The bridge drops each later output of the old world for that connection, because the old
   world stamped the old epoch.
4. The new world gets the new epoch in the arrival through `DimInput`. A failed change returns
   the player to the old world, and that return carries the current epoch too. It spawns the player with
   the same id and an empty `HeldColumns`. Pairing starts from there.

The fence covers all packets, not only entity packets: listed recipients by epoch, a dimension
target by placement. The kick of a stalled writer stays as it
is.

### Crate map

This map is a proposal of the author. It adds no crate.

- `mcrs_minecraft_replication_codec` (no Bevy) keeps the packet functions: the step of a mob
  tracker, the choice of a move packet, the spawn bundles, the list packets. It takes the value
  types of `mcrs_minecraft_replication` that the functions read: `AttributeState`,
  `PlayerEntries`, `Pose`, `record`, `wire_id`. It loses `EntityCodec`, `HoldSet`, `DeltaBase`
  per tier, `Motion`, `Delivery`, `MobTrackers`, `PlayerInput`, `Backlog`, the policy of
  `PlayerList` and the throttle state. Of the mob trackers, only the tracker step stays.
- `mcrs_minecraft_engine_entity_motion_replication` (engine) holds `Viewers`, the last-sent
  component, the entity data entries component, the index by column, the pairing system and the
  encode system. It takes `SpawnLook` and `MobSignal` as a component and a message, so that a
  vanilla crate writes them without a dependency on the codec.
- The host crates keep the tab list, the latency and the framing. They lose the entity part of
  the Muxer stage.

A rename of `mcrs_minecraft_engine_entity_motion_replication` is not part of this RFD.

## What is deleted

By the end of the migration these go. A re-export of an old path is not a deletion.

| Item | Crate or file |
|---|---|
| `Muxer`, `Muxers`, planner, viewer, subscription, tile reach, tile stream, view | `mcrs_engine_muxer`, in step 3; `chunk_stream` stays for the columns |
| each item but `ViewerId`: `TileDelta`, `TileDeltas`, `TileBlob`, `Tier`, `EntityEvent`, `ViewerBytes`, `ReplicationCodec` | `mcrs_engine_tile_delta`, in step 3; `ViewerId` stays for the columns |
| `chunk_stream`, `ViewerId`, and the crates `mcrs_engine_muxer` and `mcrs_engine_tile_delta` | in the column step |
| `ReplicationData`, `PlayerData`, `MobReport` | `mcrs_minecraft_replication`, in step 3; the crate goes in step 4 |
| `EntityCodec`, `HoldSet`, `DeltaBase` per tier, `Motion`, `Delivery`, `MobTrackers` (the tracker step stays), `PlayerInput`, `Backlog`, the policy of `PlayerList` | `mcrs_minecraft_replication_codec` |
| `EntityReplication`, `TileDeltaLog`, the Muxer plugin, the backlog, the entity part of `MuxerStage` and `MuxerLink` | `mcrs_minecraft_engine_edge` |
| `MuxerStage`, `MuxerLink` | `mcrs_minecraft_engine_edge`, in the column step |
| `PacketPayload::Replication`, `QueuedPacket::Records`, `append_deferred` and the deferred lane | `mcrs_minecraft_engine_bus`, `mcrs_minecraft_engine_bridge`, `mcrs_minecraft_network` |
| `ClientOutput.tiles` | `mcrs_minecraft_engine_channel`, in step 3 |
| the host-side stamp of `DimOutput` packets; `Stamp::of` stays for the host's own packets | `mcrs_minecraft_engine_edge`, in step 3 |
| `TileEvents`, `Replicated` | `mcrs_minecraft_engine_shared` |
| `MobNews`, `Departures`, `PublishedTile`, `hold_unseen` | `mcrs_minecraft_engine_entity_motion_replication` |
| The id grant, `EntityIdRanges`, `EntityIdRange`, `ENTITY_ID_RANGE_LEN`, `CellEntityIds`, `GlobalEntityId`, `assign_global_entity_id`, `DimInput.entity_id_grant`, `DimOutput.wants_entity_ids` | `mcrs_minecraft_engine_cells`, `mcrs_minecraft_engine_dimension` |
| `PendingPlayerSwings` | `mcrs_minecraft_engine_player_swing`; a message replaces it |
| TRK-DEV-007, and TRK-DEV-004 in two parts | `docs/spec/entity-tracking.md`, with the tests that check them |
| The design note `docs/replication.md` | `docs/` |

`Placement` of `mcrs_engine_link` stays, because other stages use it.

### Edits to `docs/spec/entity-tracking.md`

The specification names `docs/replication.md`. These edits remove each reference before the note
goes:

- the terms viewer, subject, tile, tier, delta base and spawn bundle get their own definitions;
- the even ids of the section on ids follow the allocation of this RFD;
- TRK-RNG-003 loses the choice of pairing by tiles and the cap and budget text;
- the update of a player subject loses the reference to the tiers;
- the row on the ground flag of a player subject names the codec of this RFD;
- TRK-DEV-006 goes (section "A subject at rest").

## Migration

The cut of cells lands first. After it, a dimension is one world, and the host model has no
reason left. Each step below leaves one path. A step that changes behaviour says so, and it
names the rules that a second agent checks before the step merges. The type lists of each step
are the expected deletions: the implementer of a step deletes what the compiler shows unused, and
records each difference from the list in the pull request.

1. **Ids in the dimension world.** Each world allocates its other ids without a wait, from its own
   counter of even ids (determination 11). The session counter wraps and skips live sessions.
   `wire_id` and `player_network_id` check the width. Adds `EntityIdCounter`. Deletes the grant,
   `EntityIdRanges`, `EntityIdRange`, `ENTITY_ID_RANGE_LEN`, `CellEntityIds`,
   `DimInput.entity_id_grant`, `DimOutput.wants_entity_ids`, `GlobalEntityId` and
   `assign_global_entity_id`. `assign_ids`, the mob spawn and the test fixtures of
   `mcrs_minecraft_vanilla_falling_block` and `mcrs_minecraft_vanilla_item_entity` move to
   `EntityIdCounter`. `hold_unseen` stops inserting `MotionHold`; the client keeps the marker.
   Behaviour: an entity that changes dimension gets a new id, and a world never asks for a range.
   The two tests of `mcrs_minecraft_server/tests/it/mob/entity_ids.rs` check the removed behaviour;
   they give way to a test of the counter: it starts at 2, wraps to 2 and skips live ids. Rules: a
   new rule for the id of an entity that changes dimension, written first.
2. **The tab list in the host, as the game does.** The host lists all players of the server, sends
   the profile entry before the first spawn, sends the latency at the period of the game and sends
   join and leave messages to all players. The events of `DimOutput`, with their causes, feed it.
   The host builds the list packets with the functions of `mcrs_minecraft_replication_codec`.
   Deletes the policy of `PlayerList` and its use in `EntityCodec`: the roster, the profile entry
   before a spawn, the latency map and its feed through `MuxerLink`, the join and leave messages,
   the nearest-80 policy, the linger, the period of 1200 ticks and the player count in the header.
   Behaviour: the tab list matches the game. Rules: `docs/spec/player-list.md`, PLIST-SCP-001 to
   PLIST-DEP-001.
3. **All entities in the dimension world.** Mobs, items, falling blocks and players move
   together, so one connection never has entity bytes in two lanes. Add `Viewers`, the last-sent
   component, the entity data entries, the placement epoch, the index, the leave queue, the
   pairing system, the encode system and the batch of `ClientOutput`. Every packet of a
   dimension world carries the stored epoch, and the host writes packets, batch and departures in
   that order. Migrate `mcrs_minecraft_vanilla_item_entity`, `mcrs_minecraft_vanilla_falling_block`
   and the engine mob and player systems, with their tests, to the entries and the messages.
   Deletes:
   - in `mcrs_engine_muxer`: `Muxer`, `Muxers`, planner, viewer, subscription, tile reach, tile
     stream and view; `chunk_stream` stays;
   - in `mcrs_engine_tile_delta`: each item but `ViewerId`, among them `TileDelta`, `TileDeltas`,
     `TileBlob`, `Tier`, `EntityEvent`, `ViewerBytes` and `ReplicationCodec`; `ViewerId` stays;
   - in `mcrs_minecraft_replication`: `ReplicationData`, `PlayerData` and `MobReport`;
   - in `mcrs_minecraft_replication_codec`: `EntityCodec`, `HoldSet`, `DeltaBase` per tier,
     `Motion`, `Delivery`, `MobTrackers` with its throttle state, `PlayerInput` and `Backlog`; the
     tracker step stays as a function over the last-sent component;
   - in the host: `EntityReplication`, the Muxer plugin, the backlog, `TileDeltaLog`, the entity
     part of `MuxerStage` and `MuxerLink`, `ClientOutput.tiles`, the stamp of `DimOutput` packets,
     `PacketPayload::Replication`, `QueuedPacket::Records` and `append_deferred`;
   - in the dimension world: `Replicated`, `TileEvents`, `MobNews`, `Departures`,
     `PublishedTile`, `hold_unseen` and `PendingPlayerSwings`;
   - in the specification: TRK-DEV-006, TRK-DEV-007 and the tile part of TRK-DEV-004.

   After this step, no entity uses the first model. The pull request carries the bench with many
   moving players in one dimension, before and after, and the counting-allocator test of the
   batch. Behaviour: the range is capped by the view distance; every player in range at its full
   rate; a slow client no longer loses moves; a subject at rest refreshes as the game does;
   hidden and respawned players by PLD-DTH-002 and PLD-NET-005. Rules: TRK-RNG-001, TRK-RNG-002
   without the column condition, TRK-SPN-001, TRK-SPN-002, TRK-UPD-001 to TRK-UPD-017,
   IEN-NET-004, PLD-DTH-002, PLD-NET-005, DMG-NET-003, DMG-NET-004, and a new rule for the update
   interval of a player subject, written first.
4. **Delete `mcrs_minecraft_replication`.** Moves `AttributeState`, `PlayerEntries`, `Pose`,
   `record` and `wire_id` to `mcrs_minecraft_replication_codec`, and `SpawnLook` and `MobSignal`
   to `mcrs_minecraft_engine_entity_motion_replication`. Deletes the crate. A refactor: no
   behaviour changes.
5. **The column step.** With the column pipeline, the dimension world sends columns and writes
   `HeldColumns`. Pairing gets the column condition of TRK-RNG-002 and TRK-RNG-004. Deletes
   `ColumnViews`, `chunk_stream`, `ViewerId`, `MuxerStage`, `MuxerLink`, the crates
   `mcrs_engine_tile_delta` and `mcrs_engine_muxer`, the rest of TRK-DEV-004,
   `docs/replication.md` and its references in the specification. The pull request moves this
   RFD to committed and updates the page of the subsystem on the site. Rules: TRK-RNG-002,
   TRK-RNG-004.

Step 1 and step 2 can run in parallel. Step 3 needs steps 1 and 2. Step 4 needs step 3. Step 5
needs step 4 and the column pipeline.

## What is dropped

The maintainer dropped these behaviours from the default. Each one can come back later as an
optional plugin, after a measurement shows the need and the maintainer chooses it by the
procedure of RFD 2. Below the limit of such a plugin, the result must equal the game.

- Distance tiers for players, and their per-tier bases and keyframes.
- The cap of visible players and the layers by rank.
- The byte budget per viewer and its accumulator.
- The pairing of players by a square of tiles.
- The throttle of a slow connection that drops mob moves and resends state later.
- The tab list of the 80 nearest players per dimension, the linger and the latency period of
  1200 ticks.
- The off-tick stage for entities, inline or on a thread.

Planned items that were never built are not part of this design: pinned subjects, spawn bundles
by distance, density control, edges as processes, a parallel Muxer.

## Issues

- **#102 closes.** Its premise is superseded: the dimension world, not the edge, chooses the
  recipients, by range and held columns. Its goals remain: one tracking path, the range from the
  type, real moves. Step 3 meets them.
- **#155 closes.** Its premise of a subscription by chunk in the edge core is superseded. Its
  goal remains: a broadcast is encoded once and framed once. The encode system and
  `SharedFrames` meet it. The pull request of step 3 shows the counter test.
- **#156 is reframed.** The default is the game. A visibility budget becomes a possible plugin.
  Its issue asks for a measurement first, and names the result that would justify the plugin.
- **Affected:** #784 (the tracker without the engine: the packet functions are that API), #157
  (the measurement of player info), #163 (the edge as a process: the host keeps framing and
  encryption), #787 (the order of block packets with entity packets: both now come from the
  dimension world).

## Options not chosen

- **Keep the host model with the defaults of the game.** It keeps the second world model, the
  five viewer lists and the intermediate form. It changes only the numbers.
- **Keep the throttle as an optional plugin now.** It adds a second mode with its own test
  against the game. No measurement asks for it.
- **A codec trait that does not know the game.** `ReplicationCodec` has one production
  implementation. The crates that name it already depend on game keys. Concrete functions are
  enough.
- **Keep the off-tick stage.** With replication in the projection phase, the stage holds no
  entity work. No measurement asks for a thread.
- **One last-sent state per pair.** It costs memory for each pair. The game does not need it,
  because a new viewer starts from the position base.
- **A mirror of the held columns before the column step.** It copies a host fact into the
  dimension world through `DimInput`, a second copy of one fact. Pairing without the column
  condition until the column step is the behaviour of today and needs no mirror.
- **Keep TRK-DEV-006.** The determination asks for the defaults of the game. The deviation has a
  visible case: a subject stays wrong on a client whose blocks differ from the server. Its reason
  cites the design note that this RFD deletes.

## Risks

- **Tick cost.** Pairing and encoding now run inside the tick of a dimension. The work follows
  change and due refreshes, but a crowd that moves at once costs time in that tick. The bench of
  step 3 measures it.
- **Bandwidth in a crowd.** Without tiers and a budget, a large crowd costs each viewer more
  bytes. This is the cost of parity. A plugin answers it when a measurement asks.
- **No backpressure.** Today the deferred lane drains only when the socket has room, and the
  throttle sheds mob moves. After step 3, the queue of a slow client grows. The kick of a stalled
  writer ends it: 30 s above `STALLED_WRITER_BYTES`, or when the unsent bytes are above 256 MiB.
  The 256 MiB is a trigger, not a bound: the bridge checks it before it appends the output of a
  tick, and the append itself has no limit. The memory of a stalled connection can therefore pass
  256 MiB by the output of one tick before the kick. The kick is the accepted result.
- **The column step waits for other work.** Until it lands, pairing has no column condition and
  the column path keeps the Muxer stage and `mcrs_engine_tile_delta`.

## Maintainer determination

The maintainer accepted these points on 2026-12-16.

1. One world per dimension stays. Each dimension world is a sub-app with its own thread.
2. Cells go first. A dimension is simulated as one world. A later split by shards stays possible
   because gameplay state lives on the entities and columns of the dimension world, and only
   `DimInput` and `DimOutput` cross a world.
3. Replication runs in the dimension world: components for viewers and for the last-sent state,
   one pairing system, one encode system. The host `Muxer`, `EntityCodec`, `ReplicationCodec`
   and the off-tick stage go.
4. The defaults are those of the game: the tracking range of TRK-RNG-001, which is the range of
   the type within the view distance. No tiers, cap, budget, square of 4 tiles, throttle, list of
   the 80 nearest or latency of 60 seconds.
5. The host owns the connections, the sessions, the latency and the tab list. `DimOutput`
   feeds it.
6. The held columns of a client are a player component in its dimension world.
7. The host gives player ids, stable across dimensions. Each dimension world allocates the other
   ids from its own range. `MotionHold` goes.
8. Encode once and frame once stay.
9. #102 and #155 close with this work. #156 is reframed: a budget is a possible plugin, after a
   measurement.

The maintainer accepted these points of the review on 2026-12-16.

10. The replication output batch is an exception to the rule of no allocation in a steady tick.
    The batch is one field of `ClientOutput` with three vectors: bytes, recipients and spans. Each
    vector is allocated with the exact sum of the worker lengths after the sort. The worker
    buffers and the sort index live in a `Local`. The bound is at most three allocations per
    tick, and none in a tick with no entity output. The pull request of step 3 carries the bench and the
    counting test.
11. Each dimension world keeps its own counter over the even ids in `[2, 2^31)`. It wraps to 2
    and skips the ids that are live in `NetworkIds`. Players get odd ids from the host. The host grants no
    range, and `EntityIdRanges` goes. This is the reading of "its own range" in determination 7.
12. `entity-broadcast-range-percentage` is a field of the replication plugin, 100 by default.
    The server settings fill it.
13. A subject at rest follows the game. TRK-DEV-006 goes.

14. The server stops using `MotionHold` for ids. The client keeps the marker for its own motion
    step. This is the reading of "`MotionHold` goes" in determination 7.
15. The dimension world stamps the placement epoch of each recipient. The host carries the epoch
    in the arrival of the player through `DimInput`. The leave cleanup of a viewer runs before the
    encode, in the same tick.
16. No `Bytes` is shared across worlds. The batch carries offsets into one moved buffer, and the
    host cuts the payloads after it owns the buffer.
17. Mobs, items, falling blocks and players move in one step. The bench and the counting test
    come with that step.
18. Every packet of a dimension world with listed recipients carries the session and the stored
    epoch of each recipient. A packet with the dimension as its target is fenced by the placement.
    Step 3 stops the host stamping `DimOutput` packets; the host still stamps its own packets from
    the current placement. Every player spawn from `DimInput`, at a login, an `Arrive` or a
    `Return`, carries the current epoch.
19. For each `DimOutput`, the host writes `ClientOutput.packets`, then the batch, then routes the
    departures.
20. The session counter wraps and skips the live sessions, as the id counter does. There is no
    permanent login limit.

## What would reopen this

- A bench of step 3 where pairing and encoding of a crowd in one dimension exceed the tick
  budget of that dimension.
- A measurement where the bytes per viewer of a realistic crowd exceed what a client connection
  carries. That result is the case for the plugin of #156, not for a return of the host model.
- A measurement where the memory of stalled connections without backpressure is a problem
  before the kick.
- A need to see across a boundary of worlds, such as a split of one dimension into shards. Then
  the seam is designed once, from the gameplay that exists at that time.

## Objections

A second agent that did not write this RFD read it against the code at `8de506f690`. It found
20 problems and judged the open questions of the first version. The author checked each one
against the code.

Accepted, and changed in the text:

1. Step order: the roster, the profile entry and the join messages live in `EntityCodec`, so the
   host tab list now comes before the players move (step 2).
2. The column path imports `ViewerId` and travels through `MuxerStage` and `MuxerLink`. These now
   go in the column step.
3. `PlayerSet` has no epoch check. The new target carries session and epoch for each recipient.
4. The spawn bundle comes from the position base, not the current state (TRK-SPN-002).
5. Hidden and dead players, and a respawn in the same world, now have a pairing condition and a
   path (PLD-DTH-002, PLD-NET-005).
6. The order per viewer is now defined: signals before a removal, removals, then per subject
   signals, spawn or update, velocity.
7. The removal paths at a despawn and at the leave of a viewer are now named.
8. The client uses `MotionHold`. Only the server stops using it.
9. `wire_id` truncates to 32 bits. The allocator checks the width.
10. The grant at creation exists. A counter per world replaces it (determination 11).
11. and 12. A mirror of the held columns is refused; pairing has no column condition until the
    column step, and the step graph says so.
13. The entity bytes go through the deferred lane today. The text names the encoded payload and
    the step that deletes the lane.
14. The loss of backpressure is now a risk with its bound.
15. Each type of `mcrs_minecraft_replication` now has a home.
16. The entity data entries are the extension point for types, and step 3 names the vanilla
    crates.
17. The output allocates per tick. Determination 10 grants the batch.
18. The edits to `docs/spec/entity-tracking.md` are now listed.
19. TRK-RNG-001 is stated in full, and the pairing system clamps the view distance.
20. The events of `DimOutput` carry a cause, and the order at a leave waits for its rule.

On the open questions of the first version: the reviewer agreed with an own index (now in the
proposal), with columns that land with the column pipeline (now in the proposal), and with no
separate lane (now in the proposal). It disagreed with disjoint ranges; determination 11 takes its
counter per world. It disagreed with keeping TRK-DEV-006; the text now follows the game.

Rejected: none. For finding 17 the reviewer offered three answers; the maintainer chose the
author's answer (determination 10).

A second pass read the text at `240ff0a6fe` and found 13 problems. The author checked each one
against the code. All 13 hold and are changed in the text:

1. The host stamps the epoch at arrival from its current placement, so the fence did not hold.
   The dimension world now stamps it (determination 15).
2. A viewer leaves by a despawn, so a component of its last section is gone. A leave queue that
   the despawn observer fills replaces it.
3. `MuxerStage` names `EntityCodec`. The entity part of `MuxerStage` and `MuxerLink`, and
   `TileDeltaLog`, now go in the step that deletes `EntityCodec`.
4. One recipient vector needs a span table. The batch has three vectors with reserved capacity,
   and the bound is three (determination 10).
5. Slices of one buffer share an allocation. The batch now carries offsets (determination 16).
6. Two lanes on one connection between the mob step and the player step. The two steps are now
   one (determination 17), and the backpressure risk belongs to it.
7. The bench and the counting test now come with the step that adds the allocation.
8. The `MotionHold` reading is now determination 14. Step 1 stops the insert in `hold_unseen`,
   and step 3 deletes `hold_unseen`.
9. `GlobalEntityId` draws from the same ranges and no system reads it. Step 1 deletes it, and
   `EntityIdCounter` replaces `CellEntityIds`.
10. The ranges start at 2 today. The counter covers `[2, 2^31)` and wraps to 2.
11. `player_network_id` truncates. The session counter now checks the width.
12. A respawn in the same world toggles `HiddenPlayer` and moves no entity. The cause "respawn"
    is gone from the events.
13. `Viewers` now holds only viewer entities. The encode system reads the session and the epoch
    from the viewer.

A third pass read the text at `2d4f68bbc5` and found 9 problems. All 9 hold and are changed in
the text:

1. `Muxer` names `ReplicationCodec` and `Tier`. Step 3 now deletes `Muxer` and its parts with
   them, and keeps only `chunk_stream` and `ViewerId` for the columns.
2. The host still stamped `ClientOutput.packets`. Every packet of a dimension world now carries
   the stored epoch (determination 18).
3. The order of packets, batch and departures on one connection is now stated (determination 19).
4. Capacity from the previous tick can grow. Each vector now gets the exact sum after the sort.
5. The leave scan now covers `16 × server view distance`, and a re-check drops a viewer that no
   longer exists.
6. Step 1 names the tests of the removed id behaviour, their replacement and the fixtures.
7. A refused session would stop all logins. The session counter now wraps (determination 20).
8. The despawn observer watches `Viewers`, not `Replicated`.
9. Determination 10 states the bound only.

A fourth pass read the text at `cb3000d86e` and found 7 problems. All 7 hold and are changed in
the text:

1. The host sends its own packets, such as the respawn packet, through `Stamp::of`. The stamp now
   stays for them and goes only for `DimOutput` packets.
2. `Motion`, `Delivery`, `MobTrackers`, `PlayerInput` and `Backlog` of the codec use deleted
   types. Step 3 now deletes them, and the tracker step stays.
3. The dimension target had no epoch. It stays, fenced by the placement, and determination 18
   covers only listed recipients.
4. A tick with no entity output allocates nothing. The bound is now at most three, and the worker
   buffers and the sort index live in a `Local`.
5. A failed change returns the player to the old world. Every player spawn from `DimInput` now
   carries the current epoch.
6. Columns go through `ClientOutput.packets` only after the column step. The order sentence now
   says so.
7. The deletion table now names `ENTITY_ID_RANGE_LEN`.

Rejected: none.

## References

- RFD 1: Requests for Discussion. `docs/rfd/0001-requests-for-discussion.md`.
- RFD 2: Mission, principles and values, the procedure for a deliberate difference.
  `docs/rfd/0002-mission-principles-values.md`.
- RFD 6: The host and dimension boundary. `docs/rfd/0006-host-dimension-boundary.md`.
- RFD 51: Crate boundaries by capability. `docs/rfd/0051-crate-boundaries.md`.
- The specifications of entity tracking, player death, entity damage and item entities.
  `docs/spec/entity-tracking.md`, `docs/spec/player-death.md`, `docs/spec/entity-damage.md`,
  `docs/spec/item-entity.md`.
- The design note that this RFD replaces. `docs/replication.md`.
- Pull request #1277: a dimension is one world.
- Issues #102, #155, #156, #157, #163, #784, #787.
