# Entity animation: behavioural specification

Format reference: Bedrock resource pack, `Mojang/bedrock-samples` `1.26.60.5`.

Version: see `assets/minecraft/version.json`.

This document states how the client reads animation files and animation controller files, and
how it computes the pose of a geometry from them in each frame. The file formats are those of
the Bedrock resource pack. The document does not prescribe an architecture. It states the
results that the CPU path and the GPU path must both give.
`client-entity-definition.md`, CENT-SCR-006, states when the client can skip an evaluation of
a frame without a visible change.

## 0. Conventions

### 0.1 Terms

The terms of `entity-geometry.md`, section 0.1, apply. These terms are added:

- **Clip**: one entry of an animation file. A clip has channels for bones, and fields for time
  and weight.
- **Channel**: the `rotation`, the `position` or the `scale` of one bone in one clip.
- **Keyframe**: a time in a channel, with a value `pre` and a value `post`.
- **Controller**: one entry of an animation controller file. A controller is a state machine.
- **Instance**: one clip or one controller that plays for one entity. An instance has its own
  time and its own state.
- **Play list**: the ordered list of instances that the client entity plays in one frame
  (EANIM-BLEND-002).
- **Content error**: as `entity-geometry.md`, section 0.1, defines it.
- **Entry weight**: the weight expression of an entry of the `animate` list or of a state.
- **Outgoing state** and **incoming state**: the state that a controller leaves in a cross-fade,
  and its current state in that cross-fade (EANIM-CTRL-003).
- **Frame**: one evaluation of the poses of all entities that the client draws. `Δt` is the time
  in seconds since the previous frame.
- **Pose**: for each bone of a geometry, the accumulated rotation, position and scale in file
  space.
- **Expression**: a Molang expression (`molang.md`).

### 0.2 Provenance and confidence

The labels of `registry.md`, section 0.3, apply, including the label `design`. The kinds of rule are those of `README.md`, section "Semantics, not
accidents".

### 0.3 ID prefixes

| Prefix | Subject |
|--------|---------|
| `EANIM-CLIP` | the fields of a clip |
| `EANIM-KEY` | channels, keyframes and the sample of a channel |
| `EANIM-TIME` | the time of an instance |
| `EANIM-BLEND` | the accumulation of a pose |
| `EANIM-CTRL` | controllers |
| `EANIM-FX` | effects |
| `EANIM-GPU` | the pose tolerance |
| `EANIM-DEV` | intentional deviations |

### 0.4 Scope

In scope: the animation file, the animation controller file, the time of an instance, the
sample of a channel, the accumulation of a pose, and the classification of channels.

Out of scope: the Molang language (`molang.md`) and the queries (`molang-queries.md`), the
client entity file that starts the play list (`client-entity-definition.md`), and the bone
transform (`entity-geometry.md`, EGEO-POSE-001).

---

## 1. Clips

### EANIM-CLIP-001: The animation file

- **Inputs:** a file under `animations/` of the entity pack (`entity-geometry.md`,
  EGEO-PACK-001).
- **Behavior:**
  1. The root object has `format_version` and the object `animations`.
  2. Each key of `animations` is a clip identifier, for example `animation.pig.walk`. Its value
     is the clip.
  3. The client accepts each `format_version` from `1.8.0` up. The fields do not change between
     these versions.
- **Postconditions:** each clip is a separate definition (`entity-geometry.md`,
  EGEO-PACK-002).

Provenance: `documentation`. Kind: semantic. Confidence: high.

### EANIM-CLIP-002: Fields of a clip

- **Inputs:** a clip.
- **Behavior:** the fields are:

| Field | Type | Default | Meaning |
|-------|------|---------|---------|
| `loop` | `true`, `false` or `"hold_on_last_frame"` | `false` | EANIM-TIME-002 |
| `animation_length` | number ≥ 0, seconds | item 1 | EANIM-TIME-002 |
| `anim_time_update` | expression | `query.anim_time + query.delta_time` | EANIM-TIME-001 |
| `blend_weight` | expression | `1.0` | EANIM-BLEND-002 |
| `override_previous_animation` | bool | `false` | EANIM-BLEND-003 |
| `start_delay` | expression, seconds | `0` | EANIM-TIME-003 |
| `loop_delay` | expression, seconds | `0` | EANIM-TIME-003 |
| `bones` | object | empty | bone name → channels (EANIM-KEY-001) |
| `sound_effects`, `particle_effects`, `timeline` | object | empty | EANIM-FX-001 |

  1. When `animation_length` is absent, the length is the largest time in the clip. The client
     takes the times of the keyframes of all channels, and of the keys of `timeline`,
     `sound_effects` and `particle_effects`. A clip with no such time has the length 0.
  2. The times of effects count in item 1 although the client does not play the effects
     (EANIM-FX-001).
  3. An `animation_length` that is present replaces the length of item 1, also when a keyframe
     has a larger time.
  4. An expression is a string or a number. A number is a constant expression.
- **Postconditions:** a clip with only channel values and no effects has the length 0.

Provenance: `documentation`. Kind: semantic. Confidence: high.

---

## 2. Channels and keyframes

### EANIM-KEY-001: Channels of a bone

- **Inputs:** the value of one bone in `bones`.
- **Behavior:**
  1. The object has the optional channels `rotation` (degrees), `position` (model units) and
     `scale` (a factor).
  2. The object can have `relative_to`, an object. `relative_to.rotation` with the value
     `"entity"` is EANIM-BLEND-004. The client ignores other values and logs them.
  3. When the geometry has no bone with this name, the client ignores the channels of this
     bone. This is not a content error.
  4. The client compares the bone name without regard to letter case.
- **Postconditions:** none.

Provenance: `documentation`. Kind: semantic. Confidence: high.

### EANIM-KEY-002: Forms of a value

- **Inputs:** a channel value or a keyframe value.
- **Behavior:**
  1. A number `n`, or an array `[n]`, is the vector `(n, n, n)`.
  2. An array of three elements is the vector of its elements.
  3. Each element can be a number or an expression.
  4. A channel that is a value, and not an object of keyframes, is one keyframe at time 0.
  5. Another form is a content error. The client ignores the channel.
  6. When `n` is an expression, the client evaluates it one time for each sample of the value. The
     three axes use the same result.
  7. When the expression `n` reads `this`, item 6 does not apply. The client evaluates it one time
     for each axis, because `this` has a different value on each axis (EANIM-BLEND-001).
- **Postconditions:** each value gives one number for each axis.

Provenance: `documentation` for 1 to 5; `design` for 6 and 7. Kind: semantic. Confidence: high.

### EANIM-KEY-003: Keyframes

- **Inputs:** a channel that is an object.
- **Behavior:**
  1. Each key is a time in seconds, as a decimal string. The client sorts the keyframes by
     time as numbers. The order of the keys in the file has no meaning.
  2. A key that is not a number, or a negative time, is a content error. The client ignores
     that keyframe.
  3. A value is a value of EANIM-KEY-002, or an object with `pre`, `post` and `lerp_mode`.
  4. A plain value sets `pre` and `post` to the same value.
  5. When the object has only `post`, `pre` is equal to `post`. When the object has only
     `pre`, `post` is equal to `pre`.
  6. `lerp_mode` is `"linear"` or `"catmullrom"`. The default is `"linear"`. Another value is a
     content error, and the client uses `"linear"`.
- **Postconditions:** each keyframe has a time, `pre`, `post` and a lerp mode.

Provenance: `documentation`. Kind: semantic. Confidence: high.

### EANIM-KEY-004: The sample of a channel

- **Inputs:** the keyframes `k[0..n−1]` of a channel, and the sample time `t`
  (EANIM-TIME-002).
- **Behavior:**
  1. Find `a`, the last keyframe with a time ≤ `t`, and `b`, the first keyframe with a time >
     `t`.
  2. When only `b` exists, the value is `b.pre`.
  3. When only `a` exists, the value is `a.post`.
  4. Otherwise, `α = (t − a.time) / (b.time − a.time)`.
  5. When `a` or `b` has the lerp mode `catmullrom`, the value is EANIM-KEY-005.
  6. Otherwise, the value is `a.post + (b.pre − a.post) · α`.
  7. The client interpolates each axis separately. The client does not interpolate the
     rotation as a quaternion.
- **Postconditions:** a step is a keyframe with `pre` equal to the previous value and `post`
  equal to the new value.

Provenance: `documentation`. Kind: semantic. Confidence: high.

### EANIM-KEY-005: Catmull-Rom

- **Inputs:** the keyframes `k[0..n−1]` of the channel, `a = k[i]` and `b = k[i+1]` of
  EANIM-KEY-004, `α`, and the field `loop` of the clip.
- **Behavior:**
  1. `p1 = k[i].post` and `p2 = k[i+1].pre`.
  2. `p0` is the value before the segment:
     - when `i > 0`, `p0 = k[i−1].post`;
     - when `i = 0`, `loop` is `true` and `n ≥ 3`, `p0 = k[n−2].post`;
     - otherwise, `p0 = p1`.
  3. `p3` is the value after the segment:
     - when `i + 2 ≤ n − 1`, `p3 = k[i+2].pre`;
     - when `i + 2 = n`, `loop` is `true` and `n ≥ 3`, `p3 = k[1].pre`;
     - otherwise, `p3 = p2`.
  4. The value is
     `0.5 · (2·p1 + (p2 − p0)·α + (2·p0 − 5·p1 + 4·p2 − p3)·α² + (3·p1 − p0 − 3·p2 + p3)·α³)`.
  5. The parameter is uniform in each segment: it is the `α` of EANIM-KEY-004. The time distance
     of the neighbours has no effect.
  6. The seam rule of items 2 and 3 uses `n−2` and `1`, not `n−1` and `0`. The last keyframe and
     the first keyframe of a loop are the same pose, so the neighbour is the next keyframe.
  7. The seam rule does not compare the first value with the last value, and it does not compare
     the times with `animation_length`.
  8. The seam rule changes only the neighbours of a segment. Before the first keyframe and after
     the last keyframe, the value holds (EANIM-KEY-004, items 2 and 3).
  9. The neighbours are taken from the same channel, whatever their own lerp mode is.
- **Postconditions:**
  1. The curve passes through `p1` at `α = 0` and through `p2` at `α = 1`.
  2. The speed has no jump at the seam of a looping channel when these conditions are all
     true: its first keyframe is at the time 0, its last keyframe is at `animation_length`, its
     first and last values are equal, and its first and last segments have the same time length.
- **Example:** a clip with `loop: true` has the values 0, 10, 4 and 0 on one axis at the times 0,
  1, 2 and 3, all with `catmullrom`. At the time 0.5, `p0 = 4`, `p1 = 0`, `p2 = 10` and `p3 = 4`,
  and the value is `5.125`. With `loop: false`, `p0 = 0` and the value is `5.375`.

Provenance: `documentation` (Blockbench) for 1 to 6; `design` for 7 to 9; `unresolved` for the
game (section 9, item 1). Kind: semantic. Confidence: medium.

### EANIM-KEY-006: Expressions in a keyframe

- **Inputs:** a keyframe value with an expression.
- **Behavior:**
  1. The client evaluates the expression in each frame. The client does not evaluate it one
     time at load.
  2. `query.key_frame_lerp_time` is `α` of EANIM-KEY-004 for this sample. It is 0 when only one
     of `a` and `b` exists.
  3. `this` is EANIM-BLEND-001.
  4. The client evaluates only the expressions that the sample uses: `a.post` and `b.pre`, and
     the neighbours for Catmull-Rom.
- **Postconditions:** none.

Provenance: `documentation`; `design` for 4. Kind: semantic. Confidence: medium.

---

## 3. Time

### EANIM-TIME-001: Time of an instance

- **Inputs:** a clip instance; the change `Δt` of the entity clock since the previous frame of
  the entity, divided by 20 (`molang-queries.md`, MOLQ-TIME-001, `delta_time`).
- **Behavior:**
  1. When the instance starts, `query.anim_time` is 0.
  2. In each frame, the start frame included, the client evaluates `anim_time_update`. The
     result is the new `query.anim_time`.
  3. In the start frame, `query.delta_time` is 0. In each later frame, `query.delta_time` is
     `Δt`.
  4. The client evaluates `anim_time_update` before it samples the channels of the frame.
  5. A result that is not finite is a runtime error. The time does not change in that frame.
- **Postconditions:** with the default `anim_time_update`, the time is 0 in the start frame and
  increases by `Δt` in each later frame. The time of an instance with the default
  `anim_time_update` is therefore `(C − C0) / 20`, with `C` the entity clock
  (`client-entities.md`, section 0.1) and `C0` its value in the start frame. The time does not
  increase while the entity does not tick. An `anim_time_update` that does not read
  `query.anim_time`, for example a time from the walk position, gives the same time in the start
  frame as in a later frame with the same inputs.

Provenance: `documentation` for 1 and 2; `design` for 3, 4 and 5. Kind: semantic.
Confidence: medium.

### EANIM-TIME-002: Loop modes and the sample time

- **Inputs:** an instance with the time `τ` (`query.anim_time`), the length `L` and the loop mode.
- **Behavior:**

| `loop` | `L` | Sample time `t` | The instance is finished when |
|--------|-----|-----------------|-------------------------------|
| any | `0` | `τ` | never |
| `true` | `> 0` | `τ` after the client sets `τ = τ mod L` | `τ` passes `L` for the first time |
| `"hold_on_last_frame"` | `> 0` | `min(τ, L)` | `τ ≥ L` |
| `false` | `> 0` | `τ` | `τ ≥ L` |

  1. For `loop: true`, the client reduces the stored time modulo `L` after each update, so
     that `query.anim_time` stays in `[0, L)`.
  2. A finished instance with `loop: false` adds nothing to the pose. Its channels are not
     sampled.
  3. A finished instance with `"hold_on_last_frame"` adds the pose at `t = L`.
- **Postconditions:** a clip with `L = 0` and time driven by distance never wraps.

Provenance: `documentation`; `design` for the row with `L = 0`. Kind: semantic. Confidence:
medium.

### EANIM-TIME-003: Delays

- **Inputs:** an instance of a clip with `start_delay` or `loop_delay`.
- **Behavior:**
  1. The client evaluates `start_delay` one time when the instance starts.
  2. During the start delay, `query.anim_time` stays 0 and the instance adds nothing to the
     pose.
  3. For `loop: true`, the client evaluates `loop_delay` each time that the time wraps. During
     the loop delay, the instance adds the pose at `t = 0`.
  4. A delay counts down by the time step of the entity (EANIM-TIME-001), not by the time of
     the frame. The frame in which the instance starts does not count toward the start delay.
  5. When a loop delay ends, the time of the instance is 0. This also applies to a clip with
     `anim_time_update`: its time starts again at 0.
- **Postconditions:** none.

Provenance: `documentation` for 1; `unresolved` for 2 and 3 (section 9, item 3); `design` for 4
and 5 (the documentation states no unit for the countdown; the time step of the entity stops with
the entity clock). Kind: semantic. Confidence: low.

### EANIM-TIME-004: Start and restart

- **Inputs:** an entry of the `animate` list or of a state, with its entry weight.
- **Behavior:**
  1. The instance starts when the entity first plays the entry with an entry weight that is
     not 0.
  2. When the entry weight is 0 or not finite in a frame, the instance stops. It does not update
     its time. A controller that stops is EANIM-CTRL-002, item 9.
  3. Only the entry weight of the entry itself, or of an entry that contains it, stops an
     instance. A `blend_weight` of 0 and a cross-fade factor of 0 do not stop an instance. Its
     time continues.
  4. When the entry weight becomes not 0 again, the instance starts again with the time 0.
  5. An instance in a state of a controller starts again each time that the controller enters the
     state (EANIM-CTRL-002).
  6. Each entry has its own instance. One clip in two entries has two times.
- **Postconditions:** none.

Provenance: `design` for 2 to 4 and 6 (a clip that fades out by its own weight keeps its phase);
`documentation` for 1 and 5; `unresolved` for the game in 2 and 4 (section 9, item 2). Kind:
semantic. Confidence: low.

---

## 4. Accumulation of the pose

### EANIM-BLEND-001: The pose of a frame

- **Inputs:** a baked geometry, and the play list of an entity in this frame.
- **Behavior:**
  1. At the start of the frame, the pose of each bone is: rotation = the rest rotation of the
     file, position = `(0, 0, 0)`, scale = `(1, 1, 1)`.
  2. The client applies the instances of the play list in their order (EANIM-BLEND-002).
  3. For each channel of an instance, the client samples the channel (EANIM-KEY-004) and
     changes the pose of the bone:
     - rotation: `rot = rot + w · v`, for each axis;
     - position: `pos = pos + w · v`, for each axis;
     - scale: `scl = scl · (1 + (v − 1) · w)`, for each axis.

     `w` is the weight of the instance and `v` is the sample.
  4. `this` in an expression of a channel is the value of that axis of that channel of the
     bone before the instance applies it. The value is in file space. When an entity draws more
     than one layer, the rest rotation is that of the first drawn layer that has the bone.
  5. A sample that is not finite on an axis changes nothing on that axis. Two exceptions
     apply to a channel that runs on a GPU:
     - An overflow gives an unspecified finite value in `[−1e6, 1e6]` (`molang.md`, MOL-NUM-005,
       items 6 and 7).
     - A variable or a query that is not finite is `0.0` in a rotation or position channel
       (MOL-NUM-005, item 4). This exception does not apply to a scale channel.
  6. When a controller of the play list is in a cross-fade, EANIM-CTRL-003 states how the client
     applies its instances. There, "before the instance applies it" in item 4 refers to the pose
     of the state that has the instance.
  7. After the last instance, the client converts the pose to internal space
     (`entity-geometry.md`, EGEO-SPACE-002). The bone transform (EGEO-POSE-001) uses it.
- **Postconditions:** the order of two instances changes the pose only through `this`, through
  EANIM-BLEND-003 and through EANIM-CTRL-003.

Provenance: `documentation` for 1 to 4 (the format reference adds rotation and position per
axis, and starts from the rest pose); `design` for the scale, for the layer of the rest rotation
in 4 and for 5 and 6 (EANIM-DEV-001). Kind: semantic. Confidence: medium.

### EANIM-BLEND-002: The play list and the weights

- **Inputs:** the `animate` list of a client entity (`client-entity-definition.md`,
  CENT-SCR-003), the controllers and the clips.
- **Behavior:**
  1. The client walks the `animate` list in its order.
  2. An entry that names a clip adds one clip instance.
  3. An entry that names a controller first runs the frame of that controller (EANIM-CTRL-002).
     It then adds the instances of the controller at the place of the entry, before the instances
     of the next entry.
  4. The instances of a controller are those of its current state, in the order of the entries of
     the state. During a cross-fade, the instances of the outgoing state come first, and those of
     the incoming state come after them.
  5. Items 2 to 4 apply again to each entry of a state. The walk is depth-first.
  6. The weight of a clip instance is the product of the entry weights on its path and the
     `blend_weight` of the clip. The path starts at the entry of the `animate` list. The
     cross-fade factor is not a part of this product. EANIM-CTRL-003 applies it.
  7. The client evaluates each weight expression one time in each frame, before it samples a
     channel. An absent weight is 1.
  8. An instance with a weight that is 0 or not finite is not in the play list. Its channels are
     not evaluated.
  9. The client makes the complete play list before it samples the first channel. A variable that
     an expression of a controller writes is visible to each channel of the frame.
- **Postconditions:** each instance in the play list has a finite weight that is not 0.
- **Example:** `animate` is `[a, c, b]`. The controller `c` goes from a state with `[x, y]` to a
  state with `[z]`. During the cross-fade the play list is `a, x, y, z, b`.

Provenance: `documentation` for 1 to 3 and 5 to 7; `documentation` (`client-entity-definition.md`,
CENT-SCR-003) for 9; `design` for 8 and for the outgoing state before the incoming state in 4. The
order in 4 changes no pose, because each state starts from the same pose (EANIM-CTRL-003). Kind:
semantic. Confidence: medium.

### EANIM-BLEND-003: Override of the previous pose

- **Inputs:** an instance of a clip with `override_previous_animation` true.
- **Behavior:**
  1. Before the instance applies a bone, the client sets the rotation of that bone to the rest
     rotation and the position to `(0, 0, 0)`.
  2. When the clip has a `scale` channel for that bone, the client also sets the scale to
     `(1, 1, 1)`.
  3. The client does this only for the bones that the clip has channels for.
- **Postconditions:** the instances before this one have no effect on these bones.

Provenance: `documentation` for 1; `documentation` (Blockbench) for 2 and 3. Kind: semantic.
Confidence: medium.

### EANIM-BLEND-004: Rotation relative to the entity

- **Inputs:** a bone with `relative_to.rotation` equal to `"entity"` in an instance.
- **Behavior:**
  1. The rotation part of the model transform of the bone does not include the rotations of
     its parent bones.
  2. The position of the pivot of the bone still follows the parent bones.
  3. The bone keeps this property for the frame when one instance in the play list sets it.
- **Postconditions:** the bone keeps its rotation in the space of the entity when its parent
  bone turns.

Provenance: `documentation` for 1; `design` for 2 and 3. Kind: semantic. Confidence: low.

---

## 5. Controllers

### EANIM-CTRL-001: The animation controller file

- **Inputs:** a file under `animation_controllers/` of the entity pack.
- **Behavior:**
  1. The root object has `format_version` and the object `animation_controllers`. Each key is
     a controller identifier, for example `controller.animation.frog.move`.
  2. A controller has `initial_state` (string) and `states` (object). When `initial_state` is
     absent, the initial state is the state with the name `default`.
  3. A state has these fields. Each field is optional:

| Field | Type | Default | Meaning |
|-------|------|---------|---------|
| `animations` | array | empty | entries: a short name, or an object `{ short name: weight expression }` |
| `transitions` | array | empty | entries: an object `{ state name: condition expression }` |
| `blend_transition` | number ≥ 0, seconds, or a curve | `0` | the cross-fade when the controller leaves the state (EANIM-CTRL-006) |
| `blend_via_shortest_path` | bool | `false` | EANIM-CTRL-003 |
| `variables` | object | empty | EANIM-CTRL-004 |
| `on_entry`, `on_exit` | array of strings | empty | expressions (EANIM-CTRL-002) |
| `sound_effects`, `particle_effects` | array | empty | EANIM-FX-001 |

  4. A short name resolves through the `animations` map of the client entity
     (`client-entity-definition.md`, CENT-SCR-003). It can name a clip or a controller.
  5. When the initial state of item 2 does not exist, this is a content error. The client rejects
     the controller.
  6. A transition to a state that does not exist is a content error. The client ignores that
     transition.
  7. An object in `animations` can have more than one key. Each key is one entry, in the order of
     the file.
  8. An object in `transitions` has exactly one key. Another count is a content error, and the
     client ignores the object.
  9. A short name that does not resolve is a content error of the client entity. The client
     ignores the entry. The other entries and the transitions of the controller apply.
  10. A state with no entries is valid. It adds nothing to the pose. Its transitions, variables
      and expressions apply.
- **Postconditions:** none.

Provenance: `documentation` (for 2 and 5, the Bedrock wiki and Blockbench, which omits
`initial_state` when the initial state is `default`); `design` for 8 and for 9 (the vanilla packs
have such short names). One public schema states the first state of the file as the default of
`initial_state` (section 9, item 4). Kind: semantic. Confidence: high.

### EANIM-CTRL-002: A frame of a controller

- **Inputs:** a controller instance with its current state `S`.
- **Behavior:**
  1. When the instance starts, its state is the initial state. The client runs `on_entry` of that
     state. No cross-fade is active.
  2. In each frame, the start frame included, the client first sets the variables of `S`
     (EANIM-CTRL-004).
  3. The client evaluates the conditions of the transitions of `S` in their order. The first
     condition that is not 0 selects the state `S'`. The client evaluates no more conditions.
  4. When a state `S'` is selected:
     1. The client runs `on_exit` of `S`.
     2. The client starts the cross-fade from `S` (EANIM-CTRL-003).
     3. The current state becomes `S'`.
     4. The client runs `on_entry` of `S'`.
     5. The client sets the variables of `S'`.
     6. The instances of `S'` start with the time 0.
  5. The controller changes its state at most one time in a frame. The client does not evaluate
     the transitions of `S'` in that frame.
  6. The client then evaluates the entry weights and updates the instances of the current state.
     During a cross-fade it does the same for the outgoing state. It adds the instances to the
     play list (EANIM-BLEND-002).
  7. The client joins the strings of `on_entry` and of `on_exit` into one expression, as
     `client-entity-definition.md`, CENT-SCR-002, states for scripts.
  8. A condition of the initial state that is not 0 in the start frame has no special case. The
     controller changes its state in that frame, with `on_exit` and the cross-fade of the initial
     state. The instances of the initial state start in that frame, at the time 0.
  9. When the entry weight of a controller becomes 0 or not finite, or an entry that contains it
     stops, the controller stops. The client does not run `on_exit`, evaluates no expression of
     the controller, and drops its cross-fade. The next start is item 1.
  10. A transition can name its own state. The client then does item 4 without the cross-fade: the
      instances of the state start again, and an active cross-fade stops.
- **Postconditions:** a state that the controller enters in a frame adds its pose in the same
  frame, with the cross-fade factor of EANIM-CTRL-003.

Provenance: `documentation` for 1, 3, 5, and for `on_entry` of the initial state in 8; `design` for
the order of 2, 3, 4 and 6, and for 9 and 10. Kind: semantic. Confidence: medium.

### EANIM-CTRL-003: Cross-fade

- **Inputs:** a change from the state `S` to the state `S'`; the length `B` and the weight curve
  `g` of `blend_transition` of `S` (EANIM-CTRL-006).
- **Behavior:**
  1. When `B` is 0, there is no cross-fade. The controller plays only `S'`.
  2. The cross-fade time `e` is 0 in the frame of the change. In each later frame, `e` increases
     by the time step of the entity (EANIM-TIME-001). It does not increase while the entity does
     not tick.
  3. While `e < B`, the controller is in the cross-fade. In the first frame with `e ≥ B` the
     cross-fade ends, and the instances of `S` stop.
  4. The weight of the outgoing state is `g(e)`. The weight of the incoming state is
     `f = 1 − g(e)`.
  5. Let `Q` be the pose that the instances before the controller made. The *state pose* of a
     state starts from `Q`. The client applies the instances of only that state to it, as
     EANIM-BLEND-001, items 3 to 5, and EANIM-BLEND-003 state. The weights are those of
     EANIM-BLEND-002, without `g` and `f`.
  6. `P_out` is the state pose of `S`. `P_in` is the state pose of `S'`. In a state pose, `this`
     reads the pose of that state. It does not read the other state.
  7. The pose after the controller is `P_out + f · (P_in − P_out)`, for each axis of the rotation,
     of the position and of the scale. The next entry of the play list starts from this pose.
  8. When `blend_via_shortest_path` of `S` is true, item 7 changes for the rotation only. For each
     Euler axis, in degrees in file space, the rotation is
     `P_out + f · wrap(P_in − P_out)`, with `wrap(x) = x − 360 · floor((x + 180) / 360)`.
  9. The instances of `S` continue to update their time during the cross-fade, and the client
     evaluates their entry weights. The client does not evaluate the transitions of `S` and does
     not set its variables.
  10. When the controller changes its state again during a cross-fade, the old outgoing state
      stops. The new cross-fade starts with `e = 0`. Its outgoing state is the state that the
      controller leaves, with its full state pose.
- **Postconditions:**
  1. In the frame of the change, with `g(0) = 1`, the pose is the pose of `S`.
  2. The pose has no jump at the end when `g(B) = 0`. With item 8, the rotation can jump there by
     a multiple of 360 degrees, which is the same orientation.
  3. The pose can jump when item 10 applies.
- **Example:** a bone has the rotation 170 in `S` and −170 in `S'`. At `f = 0.5` the rotation is
  0. With `blend_via_shortest_path` it is `170 + 0.5 · 20 = 180`.

Provenance: `documentation` for 1, 3, 4, 7 and 8 (the format reference states a linear
interpolation between the two states, and that the flag takes the shortest rotation for each Euler
axis); `design` for 2, 5, 6, 9 and 10, and for the direction at exactly 180 degrees in 8;
`unresolved` for the game (section 9, items 5 and 6). Kind: semantic. Confidence: medium.

### EANIM-CTRL-004: Variables of a state

- **Inputs:** the object `variables` of a state.
- **Behavior:**
  1. Each key is a name `n`. Each value has `input` (an expression) and `remap_curve` (an
     object from numbers as strings to numbers).
  2. The client sets `variable.n` to the remap of the value of `input`.
  3. The remap is linear between the two points of the curve around the value. Below the first
     point, the result is the value of the first point. Above the last point, the result is the
     value of the last point.
  4. When `remap_curve` is absent or has no point, the result is the value of `input`.
  5. The variable keeps its value until an expression writes it again. During a cross-fade, the
     client sets only the variables of the current state. The clips of the outgoing state read
     the same variable of the entity.
  6. The client sets the variables in the order of the file.
- **Postconditions:** none.

Provenance: `documentation`; `design` for 3 to 6. Kind: semantic. Confidence: medium.

### EANIM-CTRL-005: Finished animations

- **Inputs:** an expression of a state of a controller.
- **Behavior:**
  1. The *counted instances* are the clip instances of the entries of the current state. The
     instances of a nested controller and of the outgoing state do not count.
  2. An entry does not count when its entry weight was 0 or not finite in the latest update, or
     when its short name does not resolve. An instance with a `blend_weight` of 0 counts.
  3. `query.any_animation_finished` is 1 when at least one counted instance is finished
     (EANIM-TIME-002). Otherwise it is 0.
  4. `query.all_animations_finished` is 1 when each counted instance is finished. Otherwise it
     is 0. When the state has no counted instance, it is 1, and `query.any_animation_finished`
     is 0.
  5. A looping instance counts as finished after its first pass.
  6. An instance of a clip with `L = 0` counts as finished after its first frame.
  7. A condition reads the values after the latest update of the instances, which is that of the
     previous frame. In the frame in which the controller enters a state, no instance of the state
     is finished. An entry whose weight was not evaluated yet counts as not finished.
  8. Outside a controller, the two queries are 0.
- **Postconditions:** a state that waits for `query.all_animations_finished` shows each of its
  clips for one frame or more.

Provenance: `documentation` for 3, 5 and 8, and for the first sentences of 4; `documentation` (the
vanilla pack) for 6 and for the last sentence of 4: a state with a clip of `L = 0`, and a state
with no entries, leave through `query.all_animations_finished`; `design` for 1, 2 and 7 (section 9,
item 8). Kind: semantic. Confidence: medium.

### EANIM-CTRL-006: The curve of `blend_transition`

- **Inputs:** the value of `blend_transition` of a state.
- **Behavior:**
  1. A number `B ≥ 0` is the length of the cross-fade. The weight of the outgoing state is
     `g(e) = 1 − e / B`.
  2. An object is a curve. Each key is a time in seconds after the change, as a decimal string.
     Each value is a number: the weight of the outgoing state at that time.
  3. The client sorts the points by time as numbers. When the object has a point and no point at
     the time 0, the client adds the point `(0, 1)`.
  4. The length `B` is the largest time of the points. `g(e)` is the linear interpolation between
     the two points around `e`.
  5. The client does not limit the values to `[0, 1]`. The cross-fade ends at `B`, also when the
     last value is not 0.
  6. An empty object, or an object whose largest time is 0, gives `B = 0`: no cross-fade.
  7. A key that is not a number, a negative time, or a value that is not a finite number is a
     content error. The client ignores that point.
  8. A negative number, or another type of value, is a content error. The client uses 0.
- **Postconditions:** `{ "0.2": 0.0 }` is the same as `0.2`.
- **Example:** `{ "0.1": 0.8, "0.3": 0.0 }` gives `g(0) = 1`, `g(0.05) = 0.9`, `g(0.2) = 0.4` and
  `B = 0.3`.

Provenance: `documentation` for 1 to 4 (the published schema of the format states the time, the
value and the default point; Blockbench interpolates the points linearly); `design` for 5 to 8;
`unresolved` for a last value that is not 0 in the game (section 9, item 7). Kind: semantic.
Confidence: medium.

### EANIM-CTRL-007: Nested controllers

- **Inputs:** an entry of a state that names a controller.
- **Behavior:**
  1. The nested controller is an instance with its own state, as EANIM-CTRL-002 states.
  2. It starts in the first frame in which the state of the parent plays its entry with an entry
     weight that is not 0.
  3. It starts again, in its initial state, each time that the parent enters the state, and each
     time that its entry weight returns from 0.
  4. The parent runs its own frame first. The nested controllers of the state then run their
     frames, in the order of the entries. A nested controller of the incoming state thus runs
     `on_entry` after `on_entry` of the parent state.
  5. The entry weight of the nested controller multiplies the weight of each of its instances
     (EANIM-BLEND-002, item 6). It does not change `B`, `g` or a condition of the nested
     controller.
  6. While the parent state is the outgoing state of a cross-fade, the nested controller runs as
     before: it sets variables, changes its state and updates its instances. It stops when that
     cross-fade ends or stops.
  7. A nested controller in a cross-fade gives one pose (EANIM-CTRL-003, item 7) from the pose
     before its entry. The state pose of the parent continues from that pose. The result is
     computed from the inner controller to the outer controller.
  8. Controllers can be nested.
  9. The *path* of an entry is the list of controllers from the entry of the `animate` list down to
     the entry. An entry that names a controller of its own path is a content error of the client
     entity. The client ignores that entry on that path.
  10. A path has at most 32 controllers. An entry that would add a 33rd controller to its path is
      a content error of the client entity. The client ignores that entry.
  11. The tree of one client entity has at most 1024 nodes. A node is an entry that names a clip,
      or an instance of a controller. The client builds the tree in the order of the `animate`
      list, and it builds the entries of a controller before the next entry. It ignores each entry
      that would exceed the limit, with one content error for the client entity.
  12. The client reports the content error of item 10 one time for each client entity.
- **Postconditions:** the tree of the instances of a client entity is finite. The client can
  compute it at load.

Provenance: `documentation` for 1, 5 and 8; `design` for 2 to 4, 6, 7 and 9 to 12; `unresolved`
for the game in 3 and 6 (section 9, item 9). Kind: semantic. Confidence: medium.

### EANIM-CTRL-008: When weighted sums give the cross-fade

- **Inputs:** a cross-fade, one bone, and one channel kind of that bone.
- **Behavior:**
  1. In a *weighted sum*, the client applies all instances of the two states in the order of the
     play list. The weight of an instance is that of EANIM-BLEND-002, times `g(e)` for the outgoing
     state or `f` for the incoming state. For a nested controller, the factors multiply.
  2. For the rotation and for the position, the weighted sum is equal to EANIM-CTRL-003, item 7,
     when these conditions are all true:
     - no expression of a channel of this kind and this bone in the two states reads `this`;
     - no clip of the two states with this bone has `override_previous_animation`;
     - no clip of the two states sets `relative_to.rotation` for this bone (EANIM-BLEND-004).
  3. For the scale, the conditions of item 2 apply, and one more condition: at most one instance
     of the two states has a scale channel for the bone.
  4. When a condition is false, the weighted sum is a different pose. An implementation must then
     compute the two state poses and interpolate them.
  5. With `blend_via_shortest_path`, the result is the result of item 7 of EANIM-CTRL-003 minus
     `360 · f · floor((D + 180) / 360)` on each rotation axis, with `D = P_in − P_out`. When the
     conditions of item 2 are true, `D` is the sum of the weighted samples of `S'` minus the sum
     of the weighted samples of `S`. The rest rotation and `Q` have no effect on `D`.
  6. A nested controller has its own item 5. Its subtraction is a part of the state pose of the
     parent state, so the factor of that parent state multiplies it.
- **Postconditions:** an axis with `−180 ≤ D < 180` has the same result with and without
  `blend_via_shortest_path`.

Provenance: `design` (a consequence of EANIM-BLEND-001 and EANIM-CTRL-003). Kind: semantic.
Confidence: high.

---

## 6. Effects

### EANIM-FX-001: Effects are not played

- **Inputs:** `sound_effects`, `particle_effects` or `timeline` of a clip, and
  `sound_effects` or `particle_effects` of a state.
- **Behavior:**
  1. The client reads these fields and checks their shape. A wrong shape is a content error.
  2. The client does not play a sound or a particle from them.
  3. The client does not evaluate the expressions of `timeline` and of `pre_effect_script`.
- **Postconditions:** an effect does not change the pose.

Provenance: `design`. Kind: semantic. Confidence: high.

---

## 7. The processor and the pose tolerance

This document does not state which processor evaluates a slot, or when. A *slot* is a channel
of a clip, `anim_time_update` and `blend_weight` of a clip, and a weight expression of a play
list entry. The classification of slots and the transfer of values to the GPU are part of the
architecture (`docs/molang.md` and `docs/entity-render.md`). Only the result is specified.

### EANIM-GPU-003: The pose tolerance

- **Inputs:** a pose that an implementation computes, and the reference pose of the same
  inputs. The reference pose is the result of the rules of this document, with each Molang
  operation evaluated on the CPU as `molang.md` states.
- **Behavior:**
  1. The two poses must agree within these limits, for each bone and each axis of the pose:

| Value | Largest difference |
|-------|--------------------|
| rotation | `max(1e-3, 2⁻²⁰ · |r|)` radian for each Euler component, with `|r|` the larger of the two magnitudes |
| position | `max(1e-3, 2⁻²⁰ · |x|)` model unit (one model unit is one pixel, `1/16` block) |
| scale | `max(1e-4, 2⁻²⁰ · |x|)` |

     The relative term applies when one `f32` step of the value is larger than the absolute
     limit. That occurs above about 800 for a scale and above about 8000 for a rotation or a
     position.

  2. These limits apply whichever processor evaluates a slot, also when the client has no
     GPU compute and the CPU evaluates every slot.
  3. An implementation that cannot evaluate a slot of an entity type on the GPU, for example
     because the slots of the type exceed a GPU budget, evaluates the pose of that type on
     the CPU. The implementation must not replace the value of a slot with 0 or with another
     default. The full-rig cap of `client-entity-render.md`, CEREN-VIS-003, is a budget of
     another kind: over the cap, the client draws the entity as an impostor under that rule,
     and it does not compute the pose on the CPU.
  4. A locator, a leash point and a test use the reference pose.
  5. Each parity test of a pose cites this rule for its tolerance. The documents
     `client-entity-render.md`, `mob-pig.md` and `mob-frog.md` use these limits.
  6. The limits apply to an entity that the client draws with its full rig. An impostor of
     CEREN-VIS-003 has no pose to compare.
  7. A test does not apply the limits to a value at a discontinuity of an inexact function.
     A value is at a discontinuity when a change of `2⁻²⁰` relative to one input of the
     channel moves the reference value by more than the limit. Examples are `math.trunc`, a
     comparison or a branch on the result of `math.sin`, `math.cos`, `math.atan`,
     `math.atan2`, `math.asin`, `math.acos`, `math.exp`, `math.ln` or `math.pow`. The test
     reports the count of such values.
  8. A value that is subnormal on one processor and zero on the other agrees. The CPU does not
     flush subnormal inputs or results to zero; a GPU can.
- **Postconditions:** the pose that the player sees is the same within these limits, whichever
  processor evaluates a slot.

Provenance: `design` (the accuracy of the trigonometric functions of WGSL is about `2^−11`.
A vanilla walk clip multiplies a cosine by about 80°, which gives about `7e-4` radian. The
relative term of item 1 and item 7 come from the GPU fuzz of `mcrs_molang::wgsl`: above the
absolute limits one `f32` step is too large, and at a discontinuity no tolerance holds). Kind:
semantic. Confidence: medium.

---

## 8. Intentional deviations

### EANIM-DEV-001: Scale is multiplied

- **Rule:** EANIM-BLEND-001.
- **Reference:** the format reference states that channels add. It does not state the scale
  rule. Blockbench multiplies the scales, as EANIM-BLEND-001 states.
- **Visible to the client:** yes, only when two instances scale the same bone. The bone has a
  different size.
- **Test:** a differential test with two scale channels on one bone records the difference and
  passes.

---

## 9. Unresolved

Each item is a fact about the game that the public sources do not state. The rule that the item
names states the behaviour of mcrs.

1. EANIM-KEY-005: the neighbours of the first and the last Catmull-Rom segment, the seam of a loop,
   and a neighbour with a `pre` that is different from its `post`. The rule for the ends and for
   the seam is that of Blockbench. Blockbench also ends the curve at a keyframe with two values.
   Experiment: play a clip of three uneven Catmull-Rom keyframes in Bedrock, one time with
   `loop: true` and one time with `false`. Record the bone at 20 times.
2. EANIM-TIME-004: whether an instance starts again after its entry weight was 0. Experiment: play
   a clip of 2 s with `loop: false` and the weight `query.is_sneaking`. Sneak for 0.5 s, stand, and
   sneak again. Record if the clip plays from its start.
3. EANIM-TIME-003: the pose during a start delay and during a loop delay.
4. EANIM-CTRL-001: the initial state when a controller has no `initial_state` and no state
   `default`. The rule rejects it. One public schema takes the first state.
5. EANIM-CTRL-003: what `this` reads during a cross-fade, and how two states with a scale blend.
6. EANIM-CTRL-003: the pose when a controller changes its state again during a cross-fade.
7. EANIM-CTRL-006: the pose at the end of a curve whose last value is not 0.
8. EANIM-CTRL-005: whether an entry with the weight 0, a nested controller, or the outgoing state
   counts for the finished queries. Vanilla controllers that hold an adult clip and a baby clip in
   one state need the rule for the weight 0.
9. EANIM-CTRL-007: whether a nested controller starts again when its parent enters the state
   again, whether `on_exit` runs when it stops, and whether it runs in the outgoing state.
