use glam::Vec3;
use mcrs_molang::{Expression, QuerySlot, Value};
use mcrs_molang_vm::{QueryValues, RandomStream, ScalarVm, Subject, Variables};

use crate::channel::{Channel, VectorValue};
use crate::clip::{Clip, ClipBone, TimeUpdate};
use crate::entity_query::EntityQuery;
use crate::instance::{Instance, Phase, Step};
use crate::pose::{Pose, PoseBone};
use crate::pose_binding::PoseBinding;
use crate::rig::{AnimateTarget, Evaluation, Rig};

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ScriptCache {
    pub inputs: Option<Vec<Option<u64>>>,
}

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
    pub(crate) variables: Variables,
    pub(crate) random: RandomStream,
    pub(crate) queries: QueryValues,
    pub(crate) instances: Vec<Instance>,
    pub(crate) previous_clock: Option<f32>,
    pub(crate) clock: f32,
    pub(crate) delta_time: f32,
    pub(crate) initialized: bool,
    pub(crate) pre_animation: ScriptCache,
    pub(crate) scale_cache: ScriptCache,
    pub(crate) scale: Vec3,
    pub(crate) weights_cache: ScriptCache,
    pub(crate) weights: Vec<f32>,
}

impl EntityAnimation {
    #[must_use]
    pub fn new(rig: &Rig, seed: u64) -> Self {
        Self {
            variables: Variables::new(&rig.layout),
            random: RandomStream::new(seed),
            queries: QueryValues::new(rig.queries.count),
            instances: vec![Instance::default(); rig.animate.len()],
            previous_clock: None,
            clock: 0.0,
            delta_time: 0.0,
            initialized: false,
            pre_animation: ScriptCache::default(),
            scale_cache: ScriptCache::default(),
            scale: Vec3::ONE,
            weights_cache: ScriptCache::default(),
            weights: vec![0.0; rig.animate.len()],
        }
    }

    #[must_use]
    pub fn scale(&self) -> Vec3 {
        self.scale
    }

    #[must_use]
    pub fn variables(&self) -> &Variables {
        &self.variables
    }

    #[must_use]
    pub fn query_number(&self, slot: QuerySlot) -> Option<f32> {
        let raw = u32::try_from(self.queries.get(slot)?).ok()?;
        Some(f32::from_bits(raw))
    }

    #[must_use]
    pub fn instance(&self, entry: usize) -> Option<&Instance> {
        self.instances.get(entry)
    }

    pub fn set_weight(&mut self, entry: usize, weight: f32) {
        let clock = self.clock;
        let Some(instance) = self.instances.get_mut(entry) else {
            return;
        };
        if weight == 0.0 {
            *instance = Instance::default();
            return;
        }
        if matches!(instance.phase, Phase::Stopped | Phase::StartDelay) {
            instance.start(clock, 0.0);
        }
        instance.weight = weight;
    }

    pub fn set_time(&mut self, rig: &Rig, entry: usize, time: f32) {
        let clock = self.clock;
        let (Some(instance), Some(AnimateTarget::Clip(clip))) = (
            self.instances.get_mut(entry),
            rig.animate.get(entry).map(|entry| entry.target),
        ) else {
            return;
        };
        let Some(clip) = rig.clips.get(clip) else {
            return;
        };
        if instance.phase != Phase::Stopped {
            instance.phase = Phase::Playing;
            instance.set_time(clip, time, clock);
        }
    }

    pub fn update<S: QuerySource>(&mut self, rig: &Rig, vm: &mut ScalarVm, clock: f32, source: &S) {
        self.begin_frame(rig, clock, |query| source.query(query).map(Value::to_raw));
        self.run_scripts(rig, vm);
        self.update_play_list(rig, vm);
    }

    pub(crate) fn begin_frame(
        &mut self,
        rig: &Rig,
        clock: f32,
        mut source: impl FnMut(EntityQuery) -> Option<u64>,
    ) {
        self.delta_time = self
            .previous_clock
            .map_or(0.0, |previous| (clock - previous) / 20.0);
        self.previous_clock = Some(clock);
        self.clock = clock;
        for host in &rig.queries.host {
            self.set_query(host.slot, source(host.query));
        }
        self.set_number(rig.queries.delta_time, self.delta_time);
        self.set_number(rig.queries.anim_time, 0.0);
        self.set_number(rig.queries.key_frame_lerp_time, 0.0);
    }

    pub(crate) fn run_scripts(&mut self, rig: &Rig, vm: &mut ScalarVm) {
        if !self.initialized {
            self.initialized = true;
            if let Some(initialize) = &rig.initialize {
                self.number(vm, initialize, 0.0);
            }
        }
        if let Some(script) = &rig.pre_animation {
            let mut cache = core::mem::take(&mut self.pre_animation);
            if self.inputs_changed(&script.evaluation, &mut cache) {
                for expression in &script.expressions {
                    self.number(vm, expression, 0.0);
                }
            }
            self.pre_animation = cache;
        }
        let mut cache = core::mem::take(&mut self.scale_cache);
        if self.inputs_changed(&rig.scale.evaluation, &mut cache) {
            let mut values = [1.0f32; 4];
            for (value, expression) in values.iter_mut().zip(&rig.scale.expressions) {
                *value = self.number(vm, expression, 0.0);
            }
            let [all, x, y, z] = values;
            self.scale = Vec3::new(all * x, all * y, all * z);
        }
        self.scale_cache = cache;
    }

    fn update_play_list(&mut self, rig: &Rig, vm: &mut ScalarVm) {
        let mut cache = core::mem::take(&mut self.weights_cache);
        let changed = self.inputs_changed(&rig.weights, &mut cache);
        self.weights_cache = cache;
        for (index, entry) in rig.animate.iter().enumerate() {
            if changed {
                let weight = self.number(vm, &entry.weight, 0.0);
                if let Some(held) = self.weights.get_mut(index) {
                    *held = weight;
                }
            }
            let weight = self.weights.get(index).copied().unwrap_or(0.0);
            self.update_instance(rig, vm, index, weight);
        }
    }

    pub(crate) fn update_instance(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        index: usize,
        weight: f32,
    ) {
        let (Some(mut instance), Some(AnimateTarget::Clip(clip))) = (
            self.instances.get(index).copied(),
            rig.animate.get(index).map(|entry| entry.target),
        ) else {
            return;
        };
        let Some(clip) = rig.clips.get(clip) else {
            return;
        };
        if weight == 0.0 || !weight.is_finite() {
            instance = Instance::default();
        } else {
            let slots = &rig.queries;
            let started = instance.phase == Phase::Stopped;
            if started {
                self.set_number(slots.anim_time, 0.0);
                self.set_number(slots.delta_time, 0.0);
                let delay = self.number(vm, &clip.start_delay, 0.0);
                instance.start(self.clock, delay);
            }
            let step = Step {
                delta_time: if started { 0.0 } else { self.delta_time },
                clock: self.clock,
            };
            let in_loop_delay = instance.phase == Phase::LoopDelay;
            if instance.run_delay(step) {
                if in_loop_delay {
                    instance.first_update = false;
                } else {
                    self.advance_time(vm, rig, clip, &mut instance, step);
                }
            }
            self.set_number(slots.delta_time, self.delta_time);
            self.set_number(slots.anim_time, instance.time);
            instance.weight = weight * self.number(vm, &clip.blend_weight, 0.0);
            self.set_number(slots.anim_time, 0.0);
        }
        if let Some(held) = self.instances.get_mut(index) {
            *held = instance;
        }
    }

    fn advance_time(
        &mut self,
        vm: &mut ScalarVm,
        rig: &Rig,
        clip: &Clip,
        instance: &mut Instance,
        step: Step,
    ) {
        let slots = &rig.queries;
        let time = match &clip.time_update {
            TimeUpdate::Clock => instance.clock_time(step),
            TimeUpdate::Expression(expression) => {
                self.set_number(slots.anim_time, instance.time);
                self.set_number(slots.delta_time, instance.delta_time(step));
                self.number(vm, expression, 0.0)
            }
        };
        if instance.set_time(clip, time, self.clock) {
            self.set_number(slots.anim_time, instance.time);
            let delay = self.number(vm, &clip.loop_delay, 0.0);
            instance.begin_loop_delay(delay);
        }
    }

    fn inputs_changed(&self, evaluation: &Evaluation, cache: &mut ScriptCache) -> bool {
        let Evaluation::OnChange { queries, variables } = evaluation else {
            return true;
        };
        let inputs = queries
            .iter()
            .map(|slot| self.queries.get(*slot))
            .chain(variables.iter().map(|slot| self.variables.get(*slot)));
        if let Some(held) = &cache.inputs
            && held.iter().copied().eq(inputs.clone())
        {
            return false;
        }
        let held = cache.inputs.get_or_insert_default();
        held.clear();
        held.extend(inputs);
        true
    }

    pub(crate) fn set_query(&mut self, slot: QuerySlot, raw: Option<u64>) {
        self.queries.set(slot, raw);
    }

    pub(crate) fn set_number(&mut self, slot: Option<QuerySlot>, value: f32) {
        if let Some(slot) = slot {
            self.set_query(slot, Some(u64::from(value.to_bits())));
        }
    }

    pub(crate) fn number(&mut self, vm: &mut ScalarVm, expression: &Expression, this: f32) -> f32 {
        match expression {
            Expression::Constant(value) => value.as_number(),
            Expression::Program(program) => vm
                .run(
                    program,
                    &mut Subject {
                        variables: &mut self.variables,
                        queries: &self.queries,
                        this,
                        random: Some(&mut self.random),
                    },
                )
                .as_number(),
        }
    }

    fn vector(&mut self, vm: &mut ScalarVm, value: &VectorValue, current: Vec3) -> Vec3 {
        match value {
            VectorValue::Uniform(all) => Vec3::splat(self.number(vm, all, 0.0)),
            VectorValue::Axes(axes) => {
                let [x, y, z] = &**axes;
                Vec3::new(
                    self.number(vm, x, current.x),
                    self.number(vm, y, current.y),
                    self.number(vm, z, current.z),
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
        if pose.bones.len() == rig.bones.len() {
            pose.bones.fill(PoseBone::REST);
        } else {
            pose.bones.clear();
            pose.bones.resize(rig.bones.len(), PoseBone::REST);
        }
        for (entry_index, entry) in rig.animate.iter().enumerate() {
            let AnimateTarget::Clip(clip) = entry.target;
            let (Some(instance), Some(clip)) = (
                self.instances.get(entry_index).copied(),
                rig.clips.get(clip),
            ) else {
                continue;
            };
            if instance.weight == 0.0 || !instance.weight.is_finite() {
                continue;
            }
            let Some(time) = instance.sample_time(clip) else {
                continue;
            };
            self.set_number(rig.queries.anim_time, instance.time);
            let step = ClipStep {
                entry: entry_index,
                clip,
                time,
                weight: instance.weight,
            };
            self.apply_clip(rig, vm, step, &sampling, pose, &mut observe);
        }
        self.set_number(rig.queries.anim_time, 0.0);
        self.set_number(rig.queries.key_frame_lerp_time, 0.0);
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
        pose: &mut Pose,
        observe: &mut impl FnMut(usize, usize, ChannelKind, Vec3),
    ) {
        for (bone_index, clip_bone) in step.clip.bones.iter().enumerate() {
            let Some(bone) = pose.bones.get_mut(clip_bone.bone) else {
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
                self.set_number(rig.queries.key_frame_lerp_time, segment.alpha());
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
    time: f32,
    weight: f32,
}
