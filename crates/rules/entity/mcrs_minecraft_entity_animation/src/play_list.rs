use mcrs_molang::{Expression, QuerySlot, VariableSlot};
use mcrs_molang_vm::{QueryValues, RandomStream, ScalarVm, Subject, Variables};

use crate::clip::{Clip, TimeUpdate};
use crate::controller::{Controller, Fade, Running};
use crate::entity_query::EntityQuery;
use crate::instance::{Instance, Phase, Step};
use crate::play_tree::{ControllerInstance, PlayEntry};
use crate::rig::{Evaluation, Rig};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControllerState {
    pub state: usize,
    pub outgoing: Option<usize>,
    pub incoming: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ScriptCache {
    pub inputs: Option<Vec<Option<u64>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Playback {
    variables: Variables,
    random: RandomStream,
    queries: QueryValues,
    instances: Vec<Instance>,
    controllers: Vec<Option<Running>>,
    previous_clock: Option<f32>,
    clock: f32,
    delta_time: f32,
    weights_cache: ScriptCache,
    weights: Vec<f32>,
    unsettled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct EntryWeight {
    path: f32,
    entry: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Finished {
    all: bool,
    any: bool,
}

#[derive(Clone, Copy)]
struct ControllerNode<'a> {
    index: usize,
    instance: &'a ControllerInstance,
    controller: &'a Controller,
}

#[derive(Clone, Copy)]
struct Stepped {
    running: Running,
    finished: Finished,
}

impl EntryWeight {
    fn plays(self) -> bool {
        self.entry != 0.0 && self.entry.is_finite()
    }

    fn product(self) -> f32 {
        self.path * self.entry
    }
}

impl Finished {
    fn on_entry(entries: &[PlayEntry]) -> Self {
        Self {
            all: !entries
                .iter()
                .any(|entry| matches!(entry, PlayEntry::Clip(_))),
            any: false,
        }
    }
}

impl Playback {
    pub(crate) fn new(rig: &Rig, seed: u64) -> Self {
        Self {
            variables: Variables::new(&rig.layout),
            random: RandomStream::new(seed),
            queries: QueryValues::new(rig.queries.count),
            instances: vec![Instance::default(); rig.animate.len()],
            controllers: vec![None; rig.tree.instances.len()],
            previous_clock: None,
            clock: 0.0,
            delta_time: 0.0,
            weights_cache: ScriptCache::default(),
            weights: vec![0.0; rig.animate.len()],
            unsettled: false,
        }
    }

    pub(crate) fn is_unsettled(&self) -> bool {
        self.unsettled
    }

    pub(crate) fn variable_number(&self, slot: VariableSlot) -> Option<f32> {
        number(self.variables.get(slot)?)
    }

    pub(crate) fn query_number(&self, slot: QuerySlot) -> Option<f32> {
        number(self.queries.get(slot)?)
    }

    pub(crate) fn instance(&self, entry: usize) -> Option<&Instance> {
        self.instances.get(entry)
    }

    pub(crate) fn running(&self, controller: usize) -> Option<Running> {
        self.controllers.get(controller).copied().flatten()
    }

    pub(crate) fn controller_state(&self, rig: &Rig, controller: usize) -> Option<ControllerState> {
        let running = self.running(controller)?;
        let instance = rig.tree.instances.get(controller)?;
        let held = rig.tree.controllers.get(instance.controller)?;
        Some(ControllerState {
            state: running.state,
            outgoing: running.fade.map(|fade| fade.from),
            incoming: running.factor(held, running.state),
        })
    }

    pub(crate) fn set_weight(&mut self, entry: usize, weight: f32) {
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

    pub(crate) fn set_time(&mut self, rig: &Rig, entry: usize, time: f32) {
        let clock = self.clock;
        let (Some(instance), Some(clip)) = (self.instances.get_mut(entry), rig.entry_clip(entry))
        else {
            return;
        };
        if instance.phase != Phase::Stopped {
            instance.phase = Phase::Playing;
            instance.set_time(clip, time, clock);
        }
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
        self.unsettled = false;
        for host in &rig.queries.host {
            self.set_query(host.slot, source(host.query));
        }
        self.set_number(rig.queries.delta_time, self.delta_time);
        self.set_number(rig.queries.anim_time, 0.0);
        self.set_number(rig.queries.key_frame_lerp_time, 0.0);
        self.set_number(rig.queries.all_animations_finished, 0.0);
        self.set_number(rig.queries.any_animation_finished, 0.0);
    }

    pub(crate) fn summed_weight(&self, rig: &Rig, entry: usize) -> f32 {
        let mut weight = self
            .instances
            .get(entry)
            .map_or(0.0, |instance| instance.weight);
        let mut at = rig.animate.get(entry).and_then(|entry| entry.state);
        while let Some(state) = at {
            let Some(instance) = rig.tree.instances.get(state.controller) else {
                return 0.0;
            };
            let (Some(running), Some(controller)) = (
                self.running(state.controller),
                rig.tree.controllers.get(instance.controller),
            ) else {
                return 0.0;
            };
            if rig.fade_is_weighted_sum(state.controller) {
                weight *= running.factor(controller, state.state);
            }
            at = instance.parent;
        }
        weight
    }

    pub(crate) fn update_play_list(&mut self, rig: &Rig, vm: &mut ScalarVm) {
        let mut cache = core::mem::take(&mut self.weights_cache);
        let changed = self.inputs_changed(&rig.weights, &mut cache);
        self.weights_cache = cache;
        for entry in &rig.tree.entries {
            match *entry {
                PlayEntry::Clip(index) => {
                    if changed && let Some(entry) = rig.animate.get(index) {
                        let weight = self.number(vm, &entry.weight, 0.0);
                        if let Some(held) = self.weights.get_mut(index) {
                            *held = weight;
                        }
                    }
                    let weight = EntryWeight {
                        path: 1.0,
                        entry: self.weights.get(index).copied().unwrap_or(0.0),
                    };
                    self.update_instance(rig, vm, index, weight);
                }
                PlayEntry::Controller(index) => {
                    self.update_controller(rig, vm, index, 1.0, Finished::default());
                }
            }
        }
    }

    fn update_state(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        entries: &[PlayEntry],
        path: f32,
        finished: Finished,
    ) {
        for entry in entries {
            match *entry {
                PlayEntry::Clip(index) => {
                    let Some(entry) = rig.animate.get(index) else {
                        continue;
                    };
                    let weight = EntryWeight {
                        path,
                        entry: self.state_number(rig, vm, &entry.weight, finished),
                    };
                    self.update_instance(rig, vm, index, weight);
                }
                PlayEntry::Controller(index) => {
                    self.update_controller(rig, vm, index, path, finished);
                }
            }
        }
    }

    fn update_controller(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        index: usize,
        path: f32,
        finished: Finished,
    ) {
        let Some(instance) = rig.tree.instances.get(index) else {
            return;
        };
        let Some(controller) = rig.tree.controllers.get(instance.controller) else {
            return;
        };
        let weight = EntryWeight {
            path,
            entry: self.state_number(rig, vm, &instance.weight, finished),
        };
        if !weight.plays() {
            self.stop(rig, PlayEntry::Controller(index));
            return;
        }
        let node = ControllerNode {
            index,
            instance,
            controller,
        };
        let Stepped { running, finished } = self.step_controller(rig, vm, node);
        if let Some(held) = self.controllers.get_mut(index) {
            *held = Some(running);
        }
        let outgoing = running.fade.map(|fade| fade.from);
        for state in outgoing.into_iter().chain([running.state]) {
            self.update_state(rig, vm, instance.state(state), weight.product(), finished);
        }
    }

    fn step_controller(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        node: ControllerNode<'_>,
    ) -> Stepped {
        let ControllerNode {
            index,
            instance,
            controller,
        } = node;
        let mut stepped = match self.running(index) {
            Some(running) => {
                let running = Running {
                    fade: running
                        .fade
                        .and_then(|fade| self.advance_fade(rig, node, fade)),
                    ..running
                };
                Stepped {
                    running,
                    finished: self.finished(rig, instance.state(running.state)),
                }
            }
            None => self.enter(rig, vm, node, controller.initial, None),
        };
        self.set_variables(rig, vm, node, stepped);
        let from = stepped.running.state;
        let Some(state) = controller.states.get(from) else {
            return stepped;
        };
        let target = state.transitions.iter().find(|transition| {
            self.state_number(rig, vm, &transition.condition, stepped.finished) != 0.0
        });
        if let Some(target) = target.map(|transition| transition.target) {
            if let Some(on_exit) = &state.on_exit {
                self.state_number(rig, vm, on_exit, stepped.finished);
            }
            if let Some(fade) = stepped.running.fade {
                self.stop_all(rig, instance.state(fade.from));
            }
            let fade = controller
                .fades(from, target)
                .then_some(Fade { from, elapsed: 0.0 });
            if fade.is_none() {
                self.stop_all(rig, instance.state(from));
            }
            stepped = self.enter(rig, vm, node, target, fade);
            self.set_variables(rig, vm, node, stepped);
        }
        stepped
    }

    fn advance_fade(&mut self, rig: &Rig, node: ControllerNode<'_>, fade: Fade) -> Option<Fade> {
        let elapsed = fade.elapsed + self.delta_time;
        if elapsed < node.controller.fade_length(fade.from) {
            return Some(Fade { elapsed, ..fade });
        }
        self.stop_all(rig, node.instance.state(fade.from));
        None
    }

    fn enter(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        node: ControllerNode<'_>,
        state: usize,
        fade: Option<Fade>,
    ) -> Stepped {
        self.unsettled = true;
        let finished = Finished::on_entry(node.instance.state(state));
        let on_entry = node
            .controller
            .states
            .get(state)
            .and_then(|state| state.on_entry.as_ref());
        if let Some(on_entry) = on_entry {
            self.state_number(rig, vm, on_entry, finished);
        }
        Stepped {
            running: Running { state, fade },
            finished,
        }
    }

    fn set_variables(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        node: ControllerNode<'_>,
        stepped: Stepped,
    ) {
        let Some(state) = node.controller.states.get(stepped.running.state) else {
            return;
        };
        for variable in &state.variables {
            let input = self.state_number(rig, vm, &variable.input, stepped.finished);
            let value = variable.remap.value(input).unwrap_or(input);
            self.variables
                .set(variable.slot, Some(u64::from(value.to_bits())));
        }
    }

    fn finished(&self, rig: &Rig, entries: &[PlayEntry]) -> Finished {
        let mut finished = Finished {
            all: true,
            any: false,
        };
        for entry in entries {
            let PlayEntry::Clip(index) = *entry else {
                continue;
            };
            if let (Some(instance), Some(clip)) = (self.instances.get(index), rig.entry_clip(index))
                && instance.phase != Phase::Stopped
            {
                let done = instance.is_finished(clip);
                finished.all &= done;
                finished.any |= done;
            }
        }
        finished
    }

    fn state_number(
        &mut self,
        rig: &Rig,
        vm: &mut ScalarVm,
        expression: &Expression,
        finished: Finished,
    ) -> f32 {
        self.set_finished(rig, finished);
        let value = self.number(vm, expression, 0.0);
        self.set_finished(rig, Finished::default());
        value
    }

    fn set_finished(&mut self, rig: &Rig, finished: Finished) {
        let number = |value| if value { 1.0 } else { 0.0 };
        self.set_number(rig.queries.all_animations_finished, number(finished.all));
        self.set_number(rig.queries.any_animation_finished, number(finished.any));
    }

    fn update_instance(&mut self, rig: &Rig, vm: &mut ScalarVm, index: usize, weight: EntryWeight) {
        let (Some(mut instance), Some(clip)) =
            (self.instances.get(index).copied(), rig.entry_clip(index))
        else {
            return;
        };
        if !weight.plays() {
            instance = Instance::default();
        } else {
            let slots = &rig.queries;
            let started = instance.phase == Phase::Stopped;
            if started {
                self.set_number(slots.anim_time, 0.0);
                self.set_number(slots.delta_time, 0.0);
                let delay = self.number(vm, &clip.start_delay, 0.0);
                instance.start(self.clock, delay);
                self.unsettled |= rig
                    .animate
                    .get(index)
                    .is_some_and(|entry| entry.state.is_some());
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
            instance.weight = weight.product() * self.number(vm, &clip.blend_weight, 0.0);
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

    pub(crate) fn inputs_changed(&self, evaluation: &Evaluation, cache: &mut ScriptCache) -> bool {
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

    fn set_query(&mut self, slot: QuerySlot, raw: Option<u64>) {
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

    fn stop_all(&mut self, rig: &Rig, entries: &[PlayEntry]) {
        for entry in entries {
            self.stop(rig, *entry);
        }
    }

    fn stop(&mut self, rig: &Rig, entry: PlayEntry) {
        match entry {
            PlayEntry::Clip(index) => {
                if let Some(held) = self.instances.get_mut(index) {
                    *held = Instance::default();
                }
            }
            PlayEntry::Controller(index) => {
                let running = self.controllers.get_mut(index).and_then(Option::take);
                let (Some(running), Some(instance)) = (running, rig.tree.instances.get(index))
                else {
                    return;
                };
                let outgoing = running.fade.map(|fade| fade.from);
                for state in outgoing.into_iter().chain([running.state]) {
                    self.stop_all(rig, instance.state(state));
                }
            }
        }
    }
}

fn number(raw: u64) -> Option<f32> {
    Some(f32::from_bits(u32::try_from(raw).ok()?))
}
