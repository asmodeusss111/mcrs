use glam::Vec3;
use mcrs_molang::{QuerySlot, Value, VariableSlot};
use mcrs_molang_vm::ScalarVm;

use crate::channel::{Channel, VectorValue};
use crate::clip::{Clip, ClipBone};
use crate::entity_query::EntityQuery;
use crate::instance::Instance;
use crate::play_list::{ControllerState, Playback, ScriptCache};
use crate::play_tree::PlayEntry;
use crate::pose::{Pose, PoseBone, PoseTarget};
use crate::pose_binding::PoseBinding;
use crate::rig::Rig;

#[derive(Clone, Copy, Debug)]
pub struct ChannelSampling<R, S> {
    pub rest: R,
    pub samples: S,
}

pub trait QuerySource {
    fn query(&self, query: EntityQuery) -> Option<Value>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChannelKind {
    Rotation,
    Position,
    Scale,
}

impl ChannelKind {
    #[must_use]
    pub fn of(clip_bone: &ClipBone) -> [(Self, Option<&Channel>); 3] {
        [
            (Self::Rotation, clip_bone.rotation.as_ref()),
            (Self::Position, clip_bone.position.as_ref()),
            (Self::Scale, clip_bone.scale.as_ref()),
        ]
    }

    fn current(self, bone: &PoseBone, rest: Vec3) -> Vec3 {
        match self {
            Self::Rotation => rest + bone.rotation,
            Self::Position => bone.position,
            Self::Scale => bone.scale,
        }
    }

    fn apply(self, bone: &mut PoseBone, sample: Vec3, weight: f32) {
        let target = match self {
            Self::Rotation => &mut bone.rotation,
            Self::Position => &mut bone.position,
            Self::Scale => &mut bone.scale,
        };
        let mut values = target.to_array();
        for (current, value) in values.iter_mut().zip(sample.to_array()) {
            if !value.is_finite() {
                continue;
            }
            *current = match self {
                Self::Scale => *current * (1.0 + (value - 1.0) * weight),
                Self::Rotation | Self::Position => *current + weight * value,
            };
        }
        *target = Vec3::from_array(values);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EntityAnimation {
    playback: Playback,
    initialized: bool,
    pre_animation: ScriptCache,
    scale_cache: ScriptCache,
    scale: Vec3,
}

impl EntityAnimation {
    #[must_use]
    pub fn new(rig: &Rig, seed: u64) -> Self {
        Self {
            playback: Playback::new(rig, seed),
            initialized: false,
            pre_animation: ScriptCache::default(),
            scale_cache: ScriptCache::default(),
            scale: Vec3::ONE,
        }
    }

    #[must_use]
    pub fn scale(&self) -> Vec3 {
        self.scale
    }

    #[must_use]
    pub fn is_unsettled(&self) -> bool {
        self.playback.is_unsettled()
    }

    #[must_use]
    pub fn variable_number(&self, slot: VariableSlot) -> Option<f32> {
        self.playback.variable_number(slot)
    }

    #[must_use]
    pub fn query_number(&self, slot: QuerySlot) -> Option<f32> {
        self.playback.query_number(slot)
    }

    #[must_use]
    pub fn instance(&self, entry: usize) -> Option<&Instance> {
        self.playback.instance(entry)
    }

    #[must_use]
    pub fn summed_weight(&self, rig: &Rig, entry: usize) -> f32 {
        self.playback.summed_weight(rig, entry)
    }

    #[must_use]
    pub fn controller_state(&self, rig: &Rig, controller: usize) -> Option<ControllerState> {
        self.playback.controller_state(rig, controller)
    }

    pub fn set_weight(&mut self, entry: usize, weight: f32) {
        self.playback.set_weight(entry, weight);
    }

    pub fn set_time(&mut self, rig: &Rig, entry: usize, time: f32) {
        self.playback.set_time(rig, entry, time);
    }

    pub fn update<S: QuerySource>(&mut self, rig: &Rig, vm: &mut ScalarVm, clock: f32, source: &S) {
        self.playback
            .begin_frame(rig, clock, |query| source.query(query).map(Value::to_raw));
        self.run_scripts(rig, vm);
        self.playback.update_play_list(rig, vm);
    }

    fn run_scripts(&mut self, rig: &Rig, vm: &mut ScalarVm) {
        if !self.initialized {
            self.initialized = true;
            if let Some(initialize) = &rig.initialize {
                self.playback.number(vm, initialize, 0.0);
            }
        }
        if let Some(script) = &rig.pre_animation {
            let mut cache = core::mem::take(&mut self.pre_animation);
            if self.playback.inputs_changed(&script.evaluation, &mut cache) {
                for expression in &script.expressions {
                    self.playback.number(vm, expression, 0.0);
                }
            }
            self.pre_animation = cache;
        }
        let mut cache = core::mem::take(&mut self.scale_cache);
        if self
            .playback
            .inputs_changed(&rig.scale.evaluation, &mut cache)
        {
            let mut values = [1.0f32; 4];
            for (value, expression) in values.iter_mut().zip(&rig.scale.expressions) {
                *value = self.playback.number(vm, expression, 0.0);
            }
            let [all, x, y, z] = values;
            self.scale = Vec3::new(all * x, all * y, all * z);
        }
        self.scale_cache = cache;
    }

    fn vector(&mut self, vm: &mut ScalarVm, value: &VectorValue, current: Vec3) -> Vec3 {
        match value {
            VectorValue::Uniform(all) => Vec3::splat(self.playback.number(vm, all, 0.0)),
            VectorValue::Axes(axes) => {
                let [x, y, z] = &**axes;
                Vec3::new(
                    self.playback.number(vm, x, current.x),
                    self.playback.number(vm, y, current.y),
                    self.playback.number(vm, z, current.z),
                )
            }
        }
    }

    pub fn pose(&mut self, rig: &Rig, vm: &mut ScalarVm, binding: &PoseBinding, pose: &mut Pose) {
        self.pose_with(
            rig,
            vm,
            ChannelSampling {
                rest: |bone| binding.rest_rotation(bone),
                samples: |_, _, _| true,
            },
            pose,
            |_, _, _, _| {},
        );
    }

    pub fn sample_channels(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        sampling: ChannelSampling<
            impl Fn(usize) -> Vec3,
            impl Fn(usize, usize, ChannelKind) -> bool,
        >,
        pose: &mut Pose,
        observe: impl FnMut(usize, usize, ChannelKind, Vec3),
    ) {
        self.pose_with(rig, vm, sampling, pose, observe);
    }

    fn pose_with(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        sampling: ChannelSampling<
            impl Fn(usize) -> Vec3,
            impl Fn(usize, usize, ChannelKind) -> bool,
        >,
        pose: &mut Pose,
        mut observe: impl FnMut(usize, usize, ChannelKind, Vec3),
    ) {
        let target = pose.begin(rig);
        self.apply_entries(rig, vm, &rig.tree.entries, target, &sampling, &mut observe);
        self.playback.set_number(rig.queries.anim_time, 0.0);
        self.playback
            .set_number(rig.queries.key_frame_lerp_time, 0.0);
    }

    fn apply_entries(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        entries: &[PlayEntry],
        target: PoseTarget<'_>,
        sampling: &ChannelSampling<
            impl Fn(usize) -> Vec3,
            impl Fn(usize, usize, ChannelKind) -> bool,
        >,
        observe: &mut impl FnMut(usize, usize, ChannelKind, Vec3),
    ) {
        let PoseTarget { bones, scratch } = target;
        for entry in entries {
            match *entry {
                PlayEntry::Clip(entry) => {
                    if let Some(step) = self.clip_step(rig, entry) {
                        self.playback
                            .set_number(rig.queries.anim_time, step.anim_time);
                        self.apply_clip(rig, vm, step, sampling, bones, observe);
                    }
                }
                PlayEntry::Controller(index) => {
                    let (Some(running), Some(instance)) =
                        (self.playback.running(index), rig.tree.instances.get(index))
                    else {
                        continue;
                    };
                    let incoming = instance.state(running.state);
                    let controller = rig.tree.controllers.get(instance.controller);
                    let (Some(fade), Some(controller), Some((outgoing, scratch))) = (
                        running.fade,
                        controller,
                        scratch.split_at_mut_checked(bones.len()),
                    ) else {
                        let target = PoseTarget {
                            bones: &mut *bones,
                            scratch: &mut *scratch,
                        };
                        self.apply_entries(rig, vm, incoming, target, sampling, observe);
                        continue;
                    };
                    for (held, bone) in outgoing.iter_mut().zip(bones.iter()) {
                        *held = *bone;
                    }
                    for (entries, bones) in [
                        (instance.state(fade.from), &mut *outgoing),
                        (incoming, &mut *bones),
                    ] {
                        let target = PoseTarget {
                            bones,
                            scratch: &mut *scratch,
                        };
                        self.apply_entries(rig, vm, entries, target, sampling, observe);
                    }
                    let factor = running.factor(controller, running.state);
                    let shortest_path = controller.shortest_path(fade.from);
                    for (bone, outgoing) in bones.iter_mut().zip(outgoing) {
                        bone.fade_from(outgoing, factor, shortest_path);
                    }
                }
            }
        }
    }

    fn clip_step<'a>(&self, rig: &'a Rig, entry: usize) -> Option<ClipStep<'a>> {
        let instance = self.playback.instance(entry)?;
        let clip = rig.entry_clip(entry)?;
        if instance.weight == 0.0 || !instance.weight.is_finite() {
            return None;
        }
        Some(ClipStep {
            entry,
            clip,
            anim_time: instance.time,
            time: instance.sample_time(clip)?,
            weight: instance.weight,
        })
    }

    fn apply_clip(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        step: ClipStep<'_>,
        sampling: &ChannelSampling<
            impl Fn(usize) -> Vec3,
            impl Fn(usize, usize, ChannelKind) -> bool,
        >,
        bones: &mut [PoseBone],
        observe: &mut impl FnMut(usize, usize, ChannelKind, Vec3),
    ) {
        for (bone_index, clip_bone) in step.clip.bones.iter().enumerate() {
            let Some(bone) = bones.get_mut(clip_bone.bone) else {
                continue;
            };
            let rest = (sampling.rest)(clip_bone.bone);
            bone.begin(step.clip, clip_bone);
            for (kind, channel) in ChannelKind::of(clip_bone) {
                let Some(channel) = channel else {
                    continue;
                };
                if !(sampling.samples)(step.entry, bone_index, kind) {
                    continue;
                }
                let Some(segment) = channel.segment(step.time) else {
                    continue;
                };
                self.playback
                    .set_number(rig.queries.key_frame_lerp_time, segment.alpha());
                let current = kind.current(bone, rest);
                let sample = channel.sample(segment, step.clip.loop_mode, |value| {
                    self.vector(vm, value, current)
                });
                observe(step.entry, bone_index, kind, sample);
                kind.apply(bone, sample, step.weight);
            }
        }
    }
}

struct ClipStep<'a> {
    entry: usize,
    clip: &'a Clip,
    anim_time: f32,
    time: f32,
    weight: f32,
}
