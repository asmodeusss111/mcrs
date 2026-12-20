# Player list: behavioural specification

| Field | Value |
|-------|-------|
| Packets | PLAY, clientbound: `player_info_update`, `player_info_remove`, `system_chat`, `add_entity`, `remove_entities`, `tab_list`, `keep_alive`; serverbound: `client_information`, `keep_alive` |

Version: see `assets/minecraft/version.json`. Source of the packet ids:
`assets/mcrs/reports/packets.json`.

This document states which players each client holds in its player list, and when the server
adds, changes and removes an entry. It states the order of an entry against the join message,
the leave message and the spawn of the player entity. It does not state the overlay of the
client, the chat session or the game mode command. It does not prescribe an architecture.

## 0. Conventions

### 0.1 Terms

- **Online player**, **player list**: as `command-list.md`, section 0, defines them. The player
  list holds the online players of every dimension.
- **Entry**: the data that a client holds for one UUID after it receives the action "add
  player" for that UUID. Section 2 lists its fields.
- **Join**: the moment when a player becomes an online player.
- **Joiner**: the player of a join.
- **Departure**: as `command-kick.md`, section 0, defines it.
- **Receiver**: an online player whose client receives a packet.
- **Spawn bundle**: as `entity-tracking.md` defines it (TRK-SPN-001).
- **Hat bit**: the bit `0x40` of the model customisation in `client_information`.
- **Latency period**: the interval between two latency packets of PLIST-LAT-001.
- Provenance labels: `registry.md`, section 0.3. ID prefix: `PLIST`. The experiments are in
  section 7.

---

## 1. Scope

### PLIST-SCP-001: Every online player is in the list of every client

- **Behavior:** the client of each online player holds one entry for each player of the player
  list. Its own entry is one of them. The dimension of the receiver and the dimension of the
  player have no effect.
- **Postconditions:**
  - The server sends an entry only for an online player. A mob, an item or any other entity that
    is not an online player gets no entry.
  - The field "listed" of each entry is true. The server sends no entry that is not listed.
  - A dimension change and a respawn change no entry (`dimension-change.md`, DIM-CHG-006;
    `player-death.md`, PLD-RST-001 and PLD-NET-005).

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1). Kind: semantic.
Confidence: high.

### PLIST-SCP-002: No limit on the count of entries

- **Behavior:** the server sends the entry of each online player to each receiver. It has no
  limit on the count of entries, and it does not select entries by distance. The player limit
  of `command-list.md` limits only the count of online players.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E2). Kind: semantic.
Confidence: high.

### PLIST-SCP-003: No header and no footer

- **Behavior:** the server sends no `tab_list` packet. The header and the footer of the player
  list overlay stay empty.

Provenance: `source_suggested_black_box_confirmed` (experiments PLIST-E1, PLIST-E2, PLIST-E4 and
PLIST-E5). Kind: semantic. Confidence: high.

---

## 2. The entry

### PLIST-ENT-001: The actions of `player_info_update`

`player_info_update` carries a set of actions and a list of entries. The set is one byte. Bit `i`
is the action with the id `i`. Each entry is a UUID, then one field for each action of the set,
in the order of the ids.

| Id | Action | Field | Value that the server sends |
|----|--------|-------|-----------------------------|
| 0 | add player | name: String (16); properties: a VarInt count (at most 16), then for each property a name (String 64), a value (String 32767) and an Optional signature (String 1024) | the name and the properties of the profile of the player |
| 1 | initialize chat | Optional chat session data | the chat session of the player (`client-chat.md`, CHAT-SES-002), or absent |
| 2 | game mode | VarInt | the id of the game mode of the player |
| 3 | listed | Boolean | true |
| 4 | latency | VarInt | the latency of PLIST-LAT-002, in milliseconds |
| 5 | display name | Optional Text component | absent |
| 6 | list order | VarInt | 0 |
| 7 | hat | Boolean | the hat bit of the last `client_information` of the player |

`player_info_remove` carries a VarInt count, then that number of UUIDs.

- **Behavior:** the fields "listed", "display name" and "list order" have the values of the table
  in every packet. The server never sends a change of them.
- **Edge cases:**
  - Before the player sends a `client_information`, the hat field is false.
  - The order of the entries in one packet is unspecified.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1: the entries of the bots
have the hat false, and the entry of the vanilla client has the hat true). Kind: wire for the
table; semantic for the values. Confidence: high.

---

## 3. Join

### PLIST-JOIN-001: Packets to the other online players at a join

- **Behavior:** at a join, each other online player receives these packets, in this order, in
  every dimension:
  1. `system_chat` with the join message of PLIST-JOIN-003. The overlay flag is false.
  2. `player_info_update` with the eight actions of PLIST-ENT-001 and one entry: the entry of
     the joiner.
- **Postconditions:**
  - A receiver gets the entry of the joiner before any `add_entity` of the joiner.
  - A receiver in range of the joiner gets the spawn bundle of the joiner after the entry, as
    for each entity that comes into its range (`entity-tracking.md`, TRK-SPN-001).

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1: `Obs` in the Nether gets
the join message and the entry of `Recorder`, `Bot` and `Tmp`). Kind: semantic; wire for the
actions. Confidence: high.

### PLIST-JOIN-002: Packets to the joiner

- **Behavior:** after the `login` packet, the joiner receives `player_info_update` with the
  eight actions of PLIST-ENT-001. The entries are those of every online player, the entry of the
  joiner included.
- **Postconditions:**
  - The joiner gets the entry of each online player before any `add_entity` of that player.
  - The joiner gets no join message for its own join (`client-hotbar.md`, CHB-HUD-003).
- **Edge cases:** the server can put the entries in one packet or in more than one. The vanilla
  client accepts each split.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1: `Bot` gets the entries of
`Obs` and `Recorder`, then its own entry, then `add_entity` of `Recorder`). Kind: semantic; wire
for the actions; unspecified for the split. Confidence: high.

### PLIST-JOIN-003: The join message

- **Behavior:** the join message is a translation in the colour `yellow`:
  - `multiplayer.player.joined`, "%s joined the game", with the display name of the joiner as
    its argument;
  - `multiplayer.player.joined.renamed`, "%s (formerly known as %s) joined the game", when the
    profile cache of the server holds another name for the UUID of the joiner. The arguments are
    the display name of the joiner and the old name. The comparison of the two names ignores
    ASCII case.
- **Postconditions:** the server console gets the text of the message (`server-console.md`).

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E4). Kind: semantic.
Confidence: high.

### PLIST-JOIN-004: The vanilla client needs the entry before the spawn

- **Behavior:** when the vanilla client receives `add_entity` with the type `minecraft:player`
  and a UUID that has no entry, it adds no entity. The player does not appear.
- **Postconditions:** when the client receives `player_info_update` without the action "add
  player" for a UUID that has no entry, it ignores that entry.
- **Edge cases:** the check of a `player_chat` uses every entry of the client (`client-chat.md`,
  CHAT-RECV-002, step 2). A sender with an entry passes that step, also when the sender is in
  another dimension.

Provenance: `black_box_confirmed` (experiment PLIST-E3: the client logs a warning for the first
`add_entity` and for the update, and no warning for the second `add_entity`; experiment
PLIST-E1: the messages of `Bot` show with no `chat.validation_error`). Kind: client agreement.
Confidence: high.

---

## 4. Updates

### PLIST-UPD-001: An update goes to every online player

- **Behavior:** the server sends each update of an entry to every online player, in every
  dimension. The player of the entry is a receiver too.

| Event | Packet |
|-------|--------|
| The player sends `chat_session_update` | `player_info_update` with the action "initialize chat" (`client-chat.md`, CHAT-SES-002) |
| The game mode of the player changes | `player_info_update` with the action "game mode" (`command-gamemode.md`, CMD-GM-003) |
| The hat bit of the player changes | `player_info_update` with the action "hat" (PLIST-UPD-002) |
| A latency period ends | `player_info_update` with the action "latency" (PLIST-LAT-001) |

- **Postconditions:** no other event sends `player_info_update`, except the join of
  PLIST-JOIN-001 and PLIST-JOIN-002.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1: `Obs` in the Nether gets
the game mode, the hat and the latency of `Bot` in the End, and no update for the move of `Bot`
to the End). The row "initialize chat" keeps the provenance of CHAT-SES-002. Kind: semantic.
Confidence: high.

### PLIST-UPD-002: The hat

- **Behavior:** when a `client_information` in the play state changes the hat bit of the
  player, every online player receives `player_info_update` with the action "hat" and the entry
  of that player. The field is the new hat bit.
- **Edge cases:** a `client_information` that does not change the hat bit sends no update, also
  when it changes another bit of the model customisation.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1: three
`client_information` packets of `Bot` give two updates). Kind: semantic. Confidence: high.

---

## 5. Latency

### PLIST-LAT-001: The latency period

- **Behavior:** at the end of each latency period, the server sends `player_info_update` with
  only the action "latency" to every online player. The packet has one entry for each online
  player. The latency period is one counter for the whole server, not one for each player.
- **Postconditions:**
  - The latency period is at least 600 ticks and at most 601 ticks.
  - A join and a departure do not start the latency period again.

Provenance: `source_suggested_black_box_confirmed` (experiments PLIST-E1 and PLIST-E2: the packets
come about 30 seconds apart, with joins and departures between them). Kind: semantic for the
packet; unspecified for the exact length of the latency period inside the bound, and for the tick
at which the first latency period starts. Confidence: high.

### PLIST-LAT-002: The latency value

- **Inputs:** the round trip of each `keep_alive` that the client answers in the play state, in
  milliseconds.
- **Behavior:** the latency of a player starts at 0. At each answer, the new
  latency is (3 × the old latency + the round trip) / 4, rounded down.
- **Postconditions:** the entry of a join and each packet of PLIST-LAT-001 carry the latency at
  the time of the packet.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E2: with round trips of about
205 ms, `Obs` has the latency 52 after one answer and 119 after three). Kind: semantic for the
play state; unspecified for the answers in the configuration state.
Confidence: high.

---

## 6. Departure

### PLIST-DEP-001: The departure for each cause

- **Behavior:** each disconnect of an online player gives the departure of `command-kick.md`,
  KICK-005, whatever its cause. A quit of the client, a kick, a duplicate login and the stop of
  the server are such causes.
- **Postconditions:**
  - Each other online player, in every dimension, receives the leave message and
    `player_info_remove` with the UUID of the player.
  - A receiver gets `remove_entities` for the player only when it tracks the player entity. A
    receiver in another dimension gets only the leave message and `player_info_remove`.
  - On each connection, `remove_entities` comes before `player_info_remove`.
  - At a duplicate login, the departure of the old connection comes before the join of the new
    connection. Each receiver gets `player_info_remove` for the UUID, then the join message and
    the new entry for the same UUID.

Provenance: `source_suggested_black_box_confirmed` (experiment PLIST-E1: the quit of `Tmp` and the
stop of the server; `command-kick.md`, experiments KICK-E1 and KICK-E2; `command-stop.md`,
experiment STOP-E1; experiment PLIST-E5: the duplicate login). Kind: semantic. Confidence: high.

---

## 7. Experiments

Each experiment runs on the vanilla dedicated server of the game version of this document, in
offline mode, with the inputs of `tools/vanilla-server/experiments/player-list/`.

| Id | Steps | Observed result | Rules |
|----|-------|-----------------|-------|
| PLIST-E1 | Run `run.sh OUT dimensions`. `Obs` waits in the Nether, and the vanilla client `Recorder` joins in the Overworld. `Bot` joins, moves to the End and sends `hi`, `say hey`, `msg Recorder psst` and three `client_information` packets. `Recorder` sends `hello` and `/msg Bot hey`. The console sets `Bot` to spectator mode. `Tmp` joins and quits. The server stops after 90 seconds. | `Obs` gets, for `Recorder`, `Bot` and `Tmp`, the join message and then one entry with eight actions: listed true, no display name, list order 0. The hat is true only for `Recorder`. `Obs` gets `player_chat` from `Bot` and from `Recorder`, two hat updates and one game mode update for `Bot`, and a latency packet with all players each 30.05 seconds. For `Tmp`, `Obs` gets the leave message and `player_info_remove`, and no `remove_entities`. `Bot` gets the entries of `Obs` and `Recorder`, then its own entry, then `add_entity` of `Recorder`. The client of `Recorder` shows `<Bot> hi` with no `chat.validation_error`. No capture has `tab_list`. | PLIST-SCP-001, PLIST-SCP-003, PLIST-ENT-001, PLIST-JOIN-001, PLIST-JOIN-002, PLIST-JOIN-004, PLIST-UPD-001, PLIST-UPD-002, PLIST-LAT-001, PLIST-DEP-001 |
| PLIST-E2 | Run `run.sh OUT cap`. `Obs` waits in the Nether and answers each `keep_alive` 200 ms late. 85 bots join in the Overworld, with a player limit of 100. | The last bot gets 86 entries. `Obs` gets 85 join messages and a latency packet with 86 entries. The latency of `Obs` is 52, then 119. | PLIST-SCP-002, PLIST-SCP-003, PLIST-LAT-001, PLIST-LAT-002 |
| PLIST-E3 | Run the vanilla client through the injector with `inject-entry.txt`. Inject `add_entity` of a player with an unknown UUID. Then inject an entry and `add_entity` for a second UUID. Then inject a game mode update for a third, unknown UUID. | The client logs a warning for the first `add_entity` and for the update. It logs no warning for the second `add_entity`. | PLIST-JOIN-004 |
| PLIST-E4 | Run `run.sh OUT renamed`. The profile cache holds `OldBot` for the UUID of `Bot`, and `TMP` for the UUID of `Tmp`. `Obs` joins, then `Bot`, then `Tmp`. | `Obs` gets `multiplayer.player.joined.renamed` for `Bot` and `multiplayer.player.joined` for `Tmp`, in yellow. | PLIST-JOIN-003 |
| PLIST-E5 | Run `run.sh OUT duplicate`. `Obs` waits in the Nether. `Bot` joins. 3 seconds later, a second bot with the name `Bot` joins. | `Obs` gets the leave message and `player_info_remove` for the first `Bot`, then the join message and a new entry with the same UUID. No capture of PLIST-E2, PLIST-E4 and PLIST-E5 has `tab_list`. | PLIST-SCP-003, PLIST-DEP-001 |

---

## 8. Unresolved

None.
