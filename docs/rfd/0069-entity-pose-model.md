# RFD 69: The entity pose model

- Authors: andreypfau
- State: discussion
- Labels: rendering, entities, animation, rules

This RFD states how an entity gets its pose, and who computes it. Read this RFD before you add a
source of animation, a state of an animation, or a second place that computes a pose. The
specification `docs/spec/entity-animation.md` states the behaviour. The code is the source of truth
for the fields of each type.

The maintainer made the determinations in section "Decision". The rest is a proposal of the
author, and the maintainer can override each detail.

## Terms

- **Pose**: the local transform of each bone of one entity in one frame.
- **Clip**: one animation of the Bedrock animation format.
- **Controller**: a state machine of the Bedrock format. Each state plays clips and controllers.
- **Property**: a named value that the host declares and sets for an entity. A pack reads it
  through `query.property`.
- **Executor**: a program that computes the pose from the clips and the inputs.
- **Host bone**: a bone whose transform the host sets, and not a clip.
- **Locator**: a named point of a bone, for example the muzzle of a gun.

## Problem

1. **The host had no data path into a pack.** A vehicle has a turret angle, a gun angle and a
   recoil. The engine knew only the queries of the game. A mod had to compute bone matrices in Rust.
2. **Animation controllers did not play.** 87 of the 180 entity files of the vanilla pack name one.
3. **The CPU could not read a pose.** A host that needs the muzzle of a gun had to compute the
   chain of bones a second time.
4. **The model crates were in the rendering layer.** They have no Bevy and no wgpu, and a server
   needs them for a hit test. A server cannot depend on the rendering layer.

## Decision

1. **The Bedrock format is the one language of animation.** The game and a mod use the same
   format, the same compiler and the same executors. A mod gives numbers through properties. The
   pack turns the numbers into motion.
2. **One order of the pose.** The order is the rest pose, the clips, the host bones, the hierarchy,
   the locators. No source of motion has a second place in this order.
3. **Two executors, one result.** The GPU executor is the default. The CPU executor is for a model
   that the GPU cannot pose, and for a query of one bone or one locator. A test compares the two.
4. **The state of a controller is on the CPU.** A transition is an expression with writes to
   variables, and it needs the state of the previous frame. The GPU gets the weights and the times
   of the clips, and the factor of the cross-fade, as inputs.
5. **A cross-fade blends two poses, not two weights.** The states blend after the evaluation of
   each state. For most fades this is equal to a weighted sum of the clips, and the pose program
   uses the sum. `EANIM-CTRL-008` states the condition.
6. **The model, geometry and animation crates are in the rules layer.** They have no Bevy by
   default. The feature `bevy` of the animation crate adds derives only.

## Not built yet

The CPU executor computes a pose and answers a query of one bone. It does not draw. The drawing of
a pose from the CPU needs a slot in the bone buffer of the GPU, as a host bone does.

## Host bones

The place in decision 2 is reserved, and this version has no API for it. A host bone needs a slot
in the bone buffer of the GPU. The change of that buffer assigns the slot, and it adds the API.

A host bone is only for motion that data cannot state: a ragdoll, inverse kinematics, or the links
of a track. A turret, a wheel and a recoil are properties.

## Costs

- The pose programs of the vanilla pack grow from 5.5 MB to 10.8 MB of WGSL, because the clips of
  the controllers are now in them.
- 127 vanilla types need an evaluation in each frame; before, 76 did. A type with a controller that
  changes only on ticks could skip the frames outside a transition. That is not built.
- 100,000 pigs show no difference above the noise of the measurement.

## Options that we did not take

- **Bone matrices from the host as the main path.** Each mod then writes its own animation system,
  and the GPU executor has no use. A pack cannot change the motion.
- **A second format for vehicles and weapons.** It needs a second compiler, and Blockbench does not
  write it.
- **Controllers on the GPU.** The CPU reads the state for sounds and for events. A read back from
  the GPU is late by some frames.
- **A cross-fade as a change of the clip weights only.** It gives a wrong pose when a clip
  overrides the previous pose or reads `this`.
- **An impostor for a model that the GPU cannot pose.** The player sees an image near the camera,
  where a real model is needed.
