use std::fmt::Write;
use std::ops::Range;

use glam::Vec3;
use mcrs_minecraft_entity_animation::{
    AnimateEntry, AnimateTarget, Channel, ChannelKind, Clip, EntityQuery, Keyframe, LerpMode,
    LoopMode, Rig, TimeUpdate, VectorValue,
};
use mcrs_minecraft_entity_model::BakedGeometry;
use mcrs_molang::{Expression, QuerySlot, Rate, VariableSlot};
use mcrs_molang_gpu::{ChannelClass, InputRange, PureInput, PureProgram};

pub(crate) const SAMPLE_LIMIT: f32 = 1.0e6;

#[derive(Clone, Debug, PartialEq)]
pub struct EntryInputs {
    pub weight: Option<usize>,
    pub time: ClipTime,
    pub(crate) sampled: Vec<[bool; 3]>,
}

impl EntryInputs {
    pub(crate) fn samples(&self, bone: usize, kind: ChannelKind) -> bool {
        self.sampled
            .get(bone)
            .and_then(|kinds| kinds.get(kind as usize))
            .is_some_and(|sampled| *sampled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipTime {
    Clock,
    Expression,
    Start(usize),
    Value(usize),
    Unread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryInput {
    pub slot: QuerySlot,
    pub value: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VariableInput {
    pub(crate) slot: VariableSlot,
    pub(crate) value: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct StateChannel {
    pub(crate) entry: usize,
    pub(crate) bone: usize,
    pub(crate) kind: ChannelKind,
    pub(crate) axes: [Option<usize>; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlendInput {
    pub(crate) controller: usize,
    pub(crate) state: usize,
    pub(crate) outgoing: usize,
    pub(crate) incoming: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModelRest {
    pub(crate) model: u16,
    pub(crate) rotations: Vec<Option<Vec3>>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct InputLayout {
    pub(crate) values: u32,
    pub entries: Vec<EntryInputs>,
    pub queries: Vec<QueryInput>,
    pub(crate) variables: Vec<VariableInput>,
    pub(crate) channels: Vec<StateChannel>,
    pub(crate) blends: Vec<BlendInput>,
    pub(crate) rest: Vec<ModelRest>,
}

impl InputLayout {
    #[must_use]
    pub fn is_used(&self) -> bool {
        !self.queries.is_empty()
            || !self.variables.is_empty()
            || !self.channels.is_empty()
            || self.entries.iter().any(|entry| entry.weight.is_some())
    }

    #[must_use]
    pub fn needs_frame_update(&self, rig: &Rig) -> bool {
        self.variables
            .iter()
            .any(|input| !rig.variable_changes_only_on_ticks(input.slot))
            || !self.channels.is_empty()
            || !rig.controllers_change_only_on_ticks()
            || self.entries.len() != rig.animate.len()
            || rig
                .animate
                .iter()
                .zip(&self.entries)
                .any(|(entry, inputs)| {
                    let Some(clip) = entry_clip(rig, entry) else {
                        return true;
                    };
                    matches!(inputs.time, ClipTime::Value(_))
                        || !rig.changes_only_on_ticks(&entry.weight)
                        || !rig.changes_only_on_ticks(&clip.blend_weight)
                        || !is_non_positive_constant(&clip.start_delay)
                        || (clip.length > 0.0
                            && clip.loop_mode == LoopMode::Once
                            && match &clip.time_update {
                                TimeUpdate::Clock => inputs.time == ClipTime::Unread,
                                TimeUpdate::Expression(expression) => {
                                    expression.as_constant().is_none()
                                }
                            })
                })
            || self.queries.iter().any(|input| {
                rig.slot_query(input.slot)
                    .is_none_or(|query| query.rate() != Rate::EntityTick)
            })
    }

    fn query_value(&self, slot: QuerySlot) -> Option<usize> {
        self.queries
            .iter()
            .find(|input| input.slot == slot)
            .map(|input| input.value)
    }

    fn variable_value(&self, slot: VariableSlot) -> Option<usize> {
        self.variables
            .iter()
            .find(|input| input.slot == slot)
            .map(|input| input.value)
    }

    pub(crate) fn state_axes(
        &self,
        entry: usize,
        bone: usize,
        kind: ChannelKind,
    ) -> [Option<usize>; 3] {
        self.channels
            .iter()
            .find(|channel| channel.entry == entry && channel.bone == bone && channel.kind == kind)
            .map_or([None; 3], |channel| channel.axes)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PoseProgram {
    pub wgsl: String,
    pub inputs: InputLayout,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoseProgramError(pub String);

impl std::fmt::Display for PoseProgramError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for PoseProgramError {}

fn pose_input(query: EntityQuery) -> Option<(&'static str, InputRange)> {
    use EntityQuery as Q;
    let angle = InputRange::new(-180.0, 180.0);
    Some(match query {
        Q::ModifiedDistanceMoved => ("ctx.walk_position", InputRange::FINITE),
        Q::ModifiedMoveSpeed => ("ctx.walk_speed", InputRange::new(0.0, 1.0)),
        Q::TargetXRotation | Q::HeadXRotation(Some(0)) => {
            ("ctx.pitch", InputRange::new(-180.0, 180.0))
        }
        Q::TargetYRotation => ("ctx.relative_head_yaw", angle),
        Q::BodyYRotation => ("ctx.body_yaw", angle),
        Q::HeadYRotation(Some(0)) => ("ctx.head_yaw", angle),
        Q::LifeTime => ("ctx.life_time", InputRange::new(0.0, f32::MAX)),
        Q::FrameAlpha => ("ctx.partial_tick", InputRange::new(0.0, 1.0)),
        Q::DeathTicks => ("ctx.death_time", InputRange::new(0.0, f32::MAX)),
        Q::IsBaby => ("ctx.baby", InputRange::BOOLEAN),
        Q::IsAlive => ("ctx.alive", InputRange::BOOLEAN),
        _ => return None,
    })
}

struct Generator<'a> {
    rig: &'a Rig,
    inputs: &'a InputLayout,
    palette_of_bone: &'a [usize],
    written_in_channels: &'a [VariableSlot],
    functions: String,
    body: String,
    next_function: usize,
    reads_rest: bool,
}

impl PoseProgram {
    pub fn generate(
        rig: &Rig,
        palette_of_bone: &[usize],
        models: &[(u16, &BakedGeometry)],
    ) -> Result<Self, PoseProgramError> {
        let written_in_channels = channel_written_variables(rig);
        let inputs = input_layout(rig, palette_of_bone, models, &written_in_channels);
        let mut generator = Generator {
            rig,
            inputs: &inputs,
            palette_of_bone,
            written_in_channels: &written_in_channels,
            functions: String::new(),
            body: String::new(),
            next_function: 0,
            reads_rest: false,
        };
        generator.play(0..rig.animate.len(), 0)?;
        let mut wgsl = format!("const READS_REST: bool = {};\n", generator.reads_rest);
        wgsl.push_str(&generator.functions);
        wgsl.push_str("fn pose_offsets(ctx: PoseContext) {\n");
        wgsl.push_str(&generator.body);
        wgsl.push_str("}\n");
        Ok(Self { wgsl, inputs })
    }
}

enum ExprClass {
    Constant,
    Pure(PureProgram),
    State,
}

fn channel_written_variables(rig: &Rig) -> Vec<VariableSlot> {
    let mut written = Vec::new();
    let clips = rig
        .animate
        .iter()
        .filter_map(|entry| entry_clip(rig, entry));
    for clip in clips {
        for keyframe in clip_keyframes(clip) {
            for expression in keyframe.pre.axes().into_iter().chain(keyframe.post.axes()) {
                for &slot in &expression.accesses().variables_written {
                    if !written.contains(&slot) {
                        written.push(slot);
                    }
                }
            }
        }
    }
    written
}

fn classify_expr(
    rig: &Rig,
    expression: &Expression,
    written_in_channels: &[VariableSlot],
) -> ExprClass {
    match expression {
        Expression::Constant(value) if value.as_number().is_finite() => ExprClass::Constant,
        Expression::Constant(_) => ExprClass::State,
        Expression::Program(_) => match classify(rig, expression) {
            ChannelClass::Pure(program) => {
                if program.inputs().iter().any(|input| match input {
                    PureInput::Variable(slot) => written_in_channels.contains(slot),
                    _ => false,
                }) {
                    ExprClass::State
                } else {
                    ExprClass::Pure(program)
                }
            }
            ChannelClass::Constant | ChannelClass::State(_) => ExprClass::State,
        },
    }
}

fn clip_keyframes(clip: &Clip) -> impl Iterator<Item = &Keyframe> {
    clip.bones
        .iter()
        .flat_map(|bone| [&bone.rotation, &bone.position, &bone.scale])
        .flatten()
        .flat_map(|channel| &channel.keyframes)
}

fn reads_anim_time(rig: &Rig, program: &PureProgram) -> bool {
    program.inputs().iter().any(|input| match *input {
        PureInput::Query(slot) => rig.slot_query(slot) == Some(EntityQuery::AnimTime),
        _ => false,
    })
}

fn is_uniform(channel: &Channel) -> bool {
    channel
        .keyframes
        .iter()
        .flat_map(|key| [&key.pre, &key.post])
        .all(|value| matches!(value, VectorValue::Uniform(_)))
}

fn varies_with_time(channel: &Channel) -> bool {
    match channel.keyframes.as_slice() {
        [] => false,
        [key] => key.pre != key.post,
        _ => true,
    }
}

fn collect_inputs(
    rig: &Rig,
    program: &PureProgram,
    queries: &mut Vec<QuerySlot>,
    variables: &mut Vec<VariableSlot>,
) {
    for input in program.inputs() {
        match *input {
            PureInput::Query(slot) => {
                if is_record_query(rig, slot) && !queries.contains(&slot) {
                    queries.push(slot);
                }
            }
            PureInput::Variable(slot) if !variables.contains(&slot) => {
                variables.push(slot);
            }
            _ => {}
        }
    }
}

fn is_record_query(rig: &Rig, slot: QuerySlot) -> bool {
    rig.slot_query(slot)
        .is_some_and(|query| pose_input(query).is_none() && is_cpu_input(query))
}

fn reads_input_record(rig: &Rig, program: &PureProgram) -> bool {
    program.inputs().iter().any(|input| match *input {
        PureInput::Query(slot) => is_record_query(rig, slot),
        PureInput::Variable(_) => true,
        _ => false,
    })
}

fn is_non_positive_constant(expression: &Expression) -> bool {
    expression
        .as_constant()
        .is_some_and(|value| value.as_number() <= 0.0)
}

fn is_cpu_input(query: EntityQuery) -> bool {
    !query.is_animation_supplied() && query != EntityQuery::DeltaTime
}

fn input_range(query: EntityQuery) -> Option<InputRange> {
    if query == EntityQuery::AnimTime {
        return Some(InputRange::new(0.0, f32::MAX));
    }
    match pose_input(query) {
        Some((_, range)) => Some(range),
        None => is_cpu_input(query).then_some(InputRange::FINITE),
    }
}

struct PendingChannel {
    entry: usize,
    bone: usize,
    kind: ChannelKind,
    axes: [bool; 3],
    uniform: bool,
}

struct EntryPlan {
    cpu_time: bool,
    reads_time: bool,
}

struct InputScan {
    queries: Vec<QuerySlot>,
    variables: Vec<VariableSlot>,
    pending_channels: Vec<PendingChannel>,
}

fn scan_clip_channels(
    rig: &Rig,
    clip: &Clip,
    entry_index: usize,
    palette_of_bone: &[usize],
    written_in_channels: &[VariableSlot],
    scan: &mut InputScan,
) -> bool {
    let mut reads_time = false;
    for (bone_index, clip_bone) in clip.bones.iter().enumerate() {
        if palette_of_bone.get(clip_bone.bone).is_none() {
            continue;
        }
        for (kind, channel) in ChannelKind::of(clip_bone) {
            let Some(channel) = channel else {
                continue;
            };
            let (state_axes, channel_reads_time) =
                scan_channel(rig, kind, channel, written_in_channels, scan);
            reads_time |= channel_reads_time;
            if state_axes.iter().any(|&flag| flag) {
                scan.pending_channels.push(PendingChannel {
                    entry: entry_index,
                    bone: bone_index,
                    kind,
                    axes: state_axes,
                    uniform: is_uniform(channel),
                });
            }
        }
    }
    reads_time
}

fn scan_channel(
    rig: &Rig,
    kind: ChannelKind,
    channel: &Channel,
    written_in_channels: &[VariableSlot],
    scan: &mut InputScan,
) -> ([bool; 3], bool) {
    let mut state_axes = [false; 3];
    let mut pure_programs = Vec::new();
    for keyframe in &channel.keyframes {
        for value in [&keyframe.pre, &keyframe.post] {
            for (axis, expr) in value.axes().into_iter().enumerate() {
                match classify_expr(rig, expr, written_in_channels) {
                    ExprClass::Pure(program)
                        if kind != ChannelKind::Scale || !reads_input_record(rig, &program) =>
                    {
                        pure_programs.push((axis, program));
                    }
                    ExprClass::Pure(_) | ExprClass::State => {
                        if let Some(flag) = state_axes.get_mut(axis) {
                            *flag = true;
                        }
                    }
                    ExprClass::Constant => {}
                }
            }
        }
    }
    let mut reads_time = varies_with_time(channel) && state_axes.contains(&false);
    for (axis, program) in pure_programs {
        if !state_axes.get(axis).copied().unwrap_or(false) {
            reads_time |= reads_anim_time(rig, &program);
            collect_inputs(rig, &program, &mut scan.queries, &mut scan.variables);
        }
    }
    (state_axes, reads_time)
}

fn assign_layout(
    rig: &Rig,
    models: &[(u16, &BakedGeometry)],
    plans: &[Option<EntryPlan>],
    needs_input: bool,
    scan: InputScan,
) -> InputLayout {
    let mut layout = InputLayout::default();
    let mut values = 0usize;
    for (entry, plan) in rig.animate.iter().zip(plans) {
        let mut inputs = EntryInputs {
            weight: None,
            time: ClipTime::Unread,
            sampled: Vec::new(),
        };
        if let (Some(plan), AnimateTarget::Clip(clip_id)) = (plan, entry.target)
            && let Some(clip) = rig.clips.get(clip_id)
        {
            if needs_input {
                inputs.weight = Some(values);
                values += 1;
            }
            inputs.time = match &clip.time_update {
                _ if needs_input && !plan.reads_time => ClipTime::Unread,
                _ if plan.cpu_time => ClipTime::Value(values),
                TimeUpdate::Expression(_) => ClipTime::Expression,
                TimeUpdate::Clock if needs_input => ClipTime::Start(values),
                TimeUpdate::Clock => ClipTime::Clock,
            };
            if matches!(inputs.time, ClipTime::Value(_) | ClipTime::Start(_)) {
                values += 1;
            }
        }
        layout.entries.push(inputs);
    }
    for slot in scan.queries {
        layout.queries.push(QueryInput {
            slot,
            value: values,
        });
        values += 1;
    }
    for slot in scan.variables {
        layout.variables.push(VariableInput {
            slot,
            value: values,
        });
        values += 1;
    }
    for channel in scan.pending_channels {
        let mut axes = [None; 3];
        if channel.uniform {
            axes = [Some(values); 3];
            values += 1;
        } else {
            for (slot, &is_state) in axes.iter_mut().zip(&channel.axes) {
                if is_state {
                    *slot = Some(values);
                    values += 1;
                }
            }
        }
        layout.channels.push(StateChannel {
            entry: channel.entry,
            bone: channel.bone,
            kind: channel.kind,
            axes,
        });
    }
    for controller in blended_controllers(rig) {
        layout.blends.push(BlendInput {
            controller,
            state: values,
            outgoing: values + 1,
            incoming: values + 2,
        });
        values += 3;
    }
    for channel in &layout.channels {
        mark_sampled(rig, channel, &mut layout.entries);
    }
    if !layout.channels.is_empty() {
        layout.rest = models
            .iter()
            .map(|(model, geometry)| ModelRest {
                model: *model,
                rotations: rest_rotations(rig, geometry),
            })
            .collect();
    }
    layout.values = values as u32;
    layout
}

fn entry_clip<'a>(rig: &'a Rig, entry: &AnimateEntry) -> Option<&'a Clip> {
    match entry.target {
        AnimateTarget::Clip(clip) => rig.clips.get(clip),
        _ => None,
    }
}

fn mark_sampled(rig: &Rig, state: &StateChannel, entries: &mut [EntryInputs]) {
    let clips = || rig.animate.iter().map(|entry| entry_clip(rig, entry));
    let Some(clip_bone) = clips()
        .nth(state.entry)
        .flatten()
        .and_then(|clip| clip.bones.get(state.bone))
    else {
        return;
    };
    let reads_this = ChannelKind::of(clip_bone)
        .into_iter()
        .filter(|(kind, _)| *kind == state.kind)
        .filter_map(|(_, channel)| channel)
        .any(reads_this);
    for (index, (clip, inputs)) in clips().zip(entries).enumerate().take(state.entry + 1) {
        let Some(clip) = clip else {
            continue;
        };
        inputs.sampled.resize(clip.bones.len(), [false; 3]);
        for (bone, (other, kinds)) in clip.bones.iter().zip(&mut inputs.sampled).enumerate() {
            let is_state = (index, bone) == (state.entry, state.bone);
            let precedes = (index, bone) < (state.entry, state.bone);
            if (is_state || (reads_this && precedes && other.bone == clip_bone.bone))
                && let Some(sampled) = kinds.get_mut(state.kind as usize)
            {
                *sampled = true;
            }
        }
    }
}

fn reads_this(channel: &Channel) -> bool {
    channel
        .keyframes
        .iter()
        .flat_map(|key| [&key.pre, &key.post])
        .flat_map(VectorValue::axes)
        .any(|expression| expression.accesses().reads_this)
}

fn rest_rotations(rig: &Rig, geometry: &BakedGeometry) -> Vec<Option<Vec3>> {
    rig.bones
        .iter()
        .map(|name| {
            geometry
                .bones
                .iter()
                .find(|bone| bone.name.eq_ignore_ascii_case(name))
                .map(|bone| bone.file_rotation)
        })
        .collect()
}

fn has_constant_weight(weight: &Expression, blend: &Expression) -> bool {
    weight
        .as_constant()
        .zip(blend.as_constant())
        .is_some_and(|(weight, blend)| (weight.as_number() * blend.as_number()).is_finite())
}

fn input_layout(
    rig: &Rig,
    palette_of_bone: &[usize],
    models: &[(u16, &BakedGeometry)],
    written_in_channels: &[VariableSlot],
) -> InputLayout {
    let mut scan = InputScan {
        queries: Vec::new(),
        variables: Vec::new(),
        pending_channels: Vec::new(),
    };
    let mut plans = Vec::with_capacity(rig.animate.len());
    let mut needs_input = false;
    for (entry_index, entry) in rig.animate.iter().enumerate() {
        let Some(clip) = entry_clip(rig, entry) else {
            needs_input = true;
            plans.push(None);
            continue;
        };
        let has_start_delay = !is_non_positive_constant(&clip.start_delay);
        let has_loop_delay = clip.loop_mode == LoopMode::Loop
            && clip.length > 0.0
            && !is_non_positive_constant(&clip.loop_delay);
        let cpu_time = has_loop_delay
            || match &clip.time_update {
                TimeUpdate::Clock => false,
                TimeUpdate::Expression(expression) => {
                    match classify_expr(rig, expression, written_in_channels) {
                        ExprClass::State => true,
                        ExprClass::Pure(program) => {
                            reads_anim_time(rig, &program) || reads_input_record(rig, &program)
                        }
                        ExprClass::Constant => false,
                    }
                }
            };
        let reads_time = scan_clip_channels(
            rig,
            clip,
            entry_index,
            palette_of_bone,
            written_in_channels,
            &mut scan,
        );
        needs_input |= entry.state.is_some()
            || !has_constant_weight(&entry.weight, &clip.blend_weight)
            || has_start_delay
            || cpu_time;
        plans.push(Some(EntryPlan {
            cpu_time,
            reads_time,
        }));
    }
    needs_input |=
        !scan.queries.is_empty() || !scan.variables.is_empty() || !scan.pending_channels.is_empty();
    assign_layout(rig, models, &plans, needs_input, scan)
}

fn classify(rig: &Rig, expression: &Expression) -> ChannelClass {
    ChannelClass::of(expression, |slot| input_range(rig.slot_query(slot)?))
}

fn channel_name(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::Rotation => "rotation",
        ChannelKind::Position => "position",
        ChannelKind::Scale => "scale",
    }
}

fn axis_name(axis: usize) -> &'static str {
    match axis {
        0 => "x",
        1 => "y",
        _ => "z",
    }
}

fn literal(value: f32) -> String {
    format!("bitcast<f32>({:#010x}u)", value.to_bits())
}

fn controller_entries(rig: &Rig, controller: usize) -> Range<usize> {
    let mut states = (0..).map_while(|state| rig.state_entries(controller, state));
    let Some(first) = states.next() else {
        return 0..0;
    };
    let end = states.last().map_or(first.end, |last| last.end);
    first.start..end
}

fn blended_controllers(rig: &Rig) -> impl Iterator<Item = usize> {
    (0..rig.controller_count()).filter(|&controller| {
        !rig.fade_is_weighted_sum(controller) && !controller_entries(rig, controller).is_empty()
    })
}

struct SavedBones {
    palettes: Vec<usize>,
}

impl SavedBones {
    const CHANNELS: [(&'static str, &'static str); 3] =
        [("rotation", "r"), ("position", "p"), ("scale", "s")];

    fn each(&self, mut line: impl FnMut(&str, &str, usize, usize)) {
        for (slot, &palette) in self.palettes.iter().enumerate() {
            for (name, short) in Self::CHANNELS {
                line(name, short, slot, palette);
            }
        }
    }
}

impl Generator<'_> {
    fn play(&mut self, entries: Range<usize>, first_nested: usize) -> Result<(), PoseProgramError> {
        let mut at = entries.start;
        while at < entries.end {
            let blended = blended_controllers(self.rig)
                .filter(|&controller| controller >= first_nested)
                .find(|&controller| controller_entries(self.rig, controller).contains(&at));
            if let Some(controller) = blended {
                self.blend(controller)?;
                at = controller_entries(self.rig, controller).end;
                continue;
            }
            let rig = self.rig;
            let inputs = self.inputs;
            if let (Some(entry), Some(layout)) = (rig.animate.get(at), inputs.entries.get(at))
                && let Some(clip) = entry_clip(rig, entry)
            {
                self.entry(at, &entry.weight, clip, layout)?;
            }
            at += 1;
        }
        Ok(())
    }

    fn saved_bones(&self, controller: usize) -> SavedBones {
        let mut palettes = Vec::new();
        let clips = controller_entries(self.rig, controller)
            .filter_map(|entry| entry_clip(self.rig, self.rig.animate.get(entry)?));
        for clip in clips {
            for bone in &clip.bones {
                let changes = clip.override_previous
                    || ChannelKind::of(bone)
                        .into_iter()
                        .any(|(_, channel)| channel.is_some_and(|c| !c.keyframes.is_empty()));
                if let Some(&palette) = self.palette_of_bone.get(bone.bone)
                    && changes
                    && !palettes.contains(&palette)
                {
                    palettes.push(palette);
                }
            }
        }
        SavedBones { palettes }
    }

    fn blend(&mut self, controller: usize) -> Result<(), PoseProgramError> {
        let inputs = self.inputs;
        let Some(input) = inputs
            .blends
            .iter()
            .find(|input| input.controller == controller)
        else {
            return Ok(());
        };
        let saved = self.saved_bones(controller);
        let count = saved.palettes.len();
        let _ = writeln!(
            self.body,
            "    {{\n    let state_in = u32(input_value(ctx, {}u));\n    let state_out = u32(input_value(ctx, {}u));",
            input.state, input.outgoing
        );
        if count > 0 {
            for (name, short) in SavedBones::CHANNELS {
                let values: Vec<String> = saved
                    .palettes
                    .iter()
                    .map(|palette| format!("{name}[{palette}]"))
                    .collect();
                let _ = writeln!(
                    self.body,
                    "    let base_{short} = array<vec3<f32>, {count}>({});\n    var in_{short} = base_{short};\n    var out_{short} = base_{short};",
                    values.join(", ")
                );
            }
        }
        let states = (0..).map_while(|state| self.rig.state_entries(controller, state));
        for (state, entries) in states.enumerate() {
            if entries.is_empty() {
                continue;
            }
            let id = state + 1;
            let _ = writeln!(
                self.body,
                "    if (state_in == {id}u || state_out == {id}u) {{"
            );
            saved.each(|name, short, slot, palette| {
                let _ = writeln!(self.body, "    {name}[{palette}] = base_{short}[{slot}];");
            });
            self.play(entries, controller + 1)?;
            if count > 0 {
                let _ = writeln!(self.body, "    if (state_out == {id}u) {{");
                saved.each(|name, short, slot, palette| {
                    let _ = writeln!(self.body, "    out_{short}[{slot}] = {name}[{palette}];");
                });
                self.body.push_str("    } else {\n");
                saved.each(|name, short, slot, palette| {
                    let _ = writeln!(self.body, "    in_{short}[{slot}] = {name}[{palette}];");
                });
                self.body.push_str("    }\n");
            }
            self.body.push_str("    }\n");
        }
        if count > 0 {
            self.fade(controller, input, &saved);
        }
        self.body.push_str("    }\n");
        Ok(())
    }

    fn fade(&mut self, controller: usize, input: &BlendInput, saved: &SavedBones) {
        let shortest: Vec<String> = (0..)
            .map_while(|state| Some((state, self.rig.state_entries(controller, state)?)))
            .filter(|(state, _)| self.rig.fades_by_shortest_path(controller, *state))
            .map(|(state, _)| format!("state_out == {}u", state + 1))
            .collect();
        let _ = writeln!(
            self.body,
            "    if (state_out != 0u) {{\n    let blend = input_value(ctx, {}u);",
            input.incoming
        );
        if !shortest.is_empty() {
            let _ = writeln!(self.body, "    let shortest = {};", shortest.join(" || "));
        }
        saved.each(|name, short, slot, palette| {
            let turn = format!("(in_{short}[{slot}] - out_{short}[{slot}])");
            let turn = if name == "rotation" && !shortest.is_empty() {
                format!(
                    "select({turn}, {turn} - 360.0 * floor(({turn} + 180.0) / 360.0), shortest)"
                )
            } else {
                turn
            };
            let _ = writeln!(
                self.body,
                "    {name}[{palette}] = out_{short}[{slot}] + blend * {turn};"
            );
        });
        self.body.push_str("    }\n");
    }

    fn entry(
        &mut self,
        entry_index: usize,
        weight: &Expression,
        clip: &Clip,
        layout: &EntryInputs,
    ) -> Result<(), PoseProgramError> {
        let body = &mut String::new();
        let weight = if let Some(value) = layout.weight {
            format!("input_value(ctx, {value}u)")
        } else {
            let entry = self.scalar(weight, "0.0", "0.0", &clip.identifier)?;
            let blend = self.scalar(&clip.blend_weight, "0.0", "0.0", &clip.identifier)?;
            format!("({entry}) * ({blend})")
        };
        let _ = writeln!(body, "    // {}", clip.identifier);
        let _ = writeln!(body, "    {{\n    let w = {weight};");
        body.push_str("    if (w != 0.0 && w == w) {\n");
        let time = match (layout.time, &clip.time_update) {
            (ClipTime::Value(value), _) => format!("input_value(ctx, {value}u)"),
            (ClipTime::Start(value), _) => {
                format!("(ctx.clock - input_value(ctx, {value}u)) / 20.0")
            }
            (ClipTime::Expression, TimeUpdate::Expression(expression)) => {
                self.scalar(expression, "0.0", "0.0", &clip.identifier)?
            }
            (ClipTime::Unread, _) => "0.0".to_owned(),
            (ClipTime::Clock | ClipTime::Expression, _) => "ctx.clock / 20.0".to_owned(),
        };
        let _ = writeln!(body, "    var anim_time = {time};");
        let length = clip.length;
        let mut sample_time = "anim_time".to_owned();
        if length > 0.0 {
            match clip.loop_mode {
                LoopMode::Loop => {
                    let _ = writeln!(
                        body,
                        "    anim_time = anim_time - floor(anim_time / {l}) * {l};\n    anim_time = select(anim_time, 0.0, anim_time >= {l});",
                        l = literal(length)
                    );
                }
                LoopMode::HoldOnLastFrame => {
                    sample_time = format!("min(anim_time, {})", literal(length));
                }
                LoopMode::Once => {
                    let _ = writeln!(body, "    if (anim_time < {}) {{", literal(length));
                }
            }
        }
        let _ = writeln!(body, "    let t = {sample_time};");
        for (bone_index, clip_bone) in clip.bones.iter().enumerate() {
            let Some(&palette) = self.palette_of_bone.get(clip_bone.bone) else {
                continue;
            };
            if clip_bone.relative_to_entity {
                let _ = writeln!(body, "    relative_to_entity[{palette}] = true;");
            }
            if clip.override_previous {
                let _ = writeln!(
                    body,
                    "    rotation[{palette}] = vec3<f32>(0.0); position[{palette}] = vec3<f32>(0.0);"
                );
                if clip_bone.scale.is_some() {
                    let _ = writeln!(body, "    scale[{palette}] = vec3<f32>(1.0);");
                }
            }
            for (kind, channel) in ChannelKind::of(clip_bone) {
                let Some(channel) = channel.filter(|channel| !channel.keyframes.is_empty()) else {
                    continue;
                };
                let name = channel_name(kind);
                let this = |axis: usize| match kind {
                    ChannelKind::Rotation => {
                        format!("(rest[{palette}][{axis}] + rotation[{palette}][{axis}])")
                    }
                    ChannelKind::Position | ChannelKind::Scale => {
                        format!("{name}[{palette}][{axis}]")
                    }
                };
                let axes = self.inputs.state_axes(entry_index, bone_index, kind);
                let context = format!("{}/{name}", clip.identifier);
                let sample = self.sample(channel, clip.loop_mode, axes, &this, &context)?;
                let _ = writeln!(body, "    {{\n{sample}");
                let apply = match kind {
                    ChannelKind::Scale => format!(
                        "        scale[{palette}] = scale[{palette}] * (1.0 + (v - 1.0) * w);"
                    ),
                    ChannelKind::Rotation | ChannelKind::Position => {
                        format!("        {name}[{palette}] = {name}[{palette}] + w * v;")
                    }
                };
                let _ = writeln!(body, "{apply}\n    }}");
            }
        }
        if length > 0.0 && clip.loop_mode == LoopMode::Once {
            body.push_str("    }\n");
        }
        body.push_str("    }\n    }\n");
        self.body.push_str(body);
        Ok(())
    }

    fn sample(
        &mut self,
        channel: &Channel,
        loop_mode: LoopMode,
        state_axes: [Option<usize>; 3],
        this: &impl Fn(usize) -> String,
        context: &str,
    ) -> Result<String, PoseProgramError> {
        if let [Some(x), Some(y), Some(z)] = state_axes {
            return Ok(format!(
                "        let v = vec3<f32>(input_value(ctx, {x}u), input_value(ctx, {y}u), input_value(ctx, {z}u));\n"
            ));
        }
        let keys = &channel.keyframes;
        let mut out = String::from("        var v = vec3<f32>(0.0);\n");
        let Some(last) = keys.len().checked_sub(1) else {
            return Ok(out);
        };
        let side = |generator: &mut Self, value: &VectorValue| {
            if let VectorValue::Uniform(all) = value {
                let all = generator.scalar(all, "0.0", "anim_time", context)?;
                return Ok(format!("vec3<f32>({all})"));
            }
            let mut axes = Vec::with_capacity(3);
            for (axis, expression) in value.axes().into_iter().enumerate() {
                if state_axes.get(axis).copied().flatten().is_some() {
                    axes.push("0.0".to_owned());
                } else {
                    axes.push(generator.scalar(expression, &this(axis), "anim_time", context)?);
                }
            }
            Ok::<String, PoseProgramError>(format!("vec3<f32>({})", axes.join(", ")))
        };
        let (Some(first), Some(last)) = (keys.first(), keys.get(last)) else {
            return Ok(out);
        };
        let pre = side(self, &first.pre)?;
        let _ = writeln!(
            out,
            "        if (t < {}) {{ v = {pre}; }}",
            literal(first.time)
        );
        for (from, pair) in keys.windows(2).enumerate() {
            let [a, b] = pair else {
                continue;
            };
            let p1 = side(self, &a.post)?;
            let p2 = side(self, &b.pre)?;
            let _ = writeln!(
                out,
                "        else if (t < {tb}) {{\n            let alpha = (t - {ta}) / ({tb} - {ta});\n            let p1 = {p1};\n            let p2 = {p2};",
                ta = literal(a.time),
                tb = literal(b.time),
            );
            if a.lerp_mode == LerpMode::CatmullRom || b.lerp_mode == LerpMode::CatmullRom {
                let [before, after] = channel.neighbours(from, loop_mode);
                let p0 = match before.and_then(|index| keys.get(index)) {
                    Some(before) => side(self, &before.post)?,
                    None => "p1".to_owned(),
                };
                let p3 = match after.and_then(|index| keys.get(index)) {
                    Some(after) => side(self, &after.pre)?,
                    None => "p2".to_owned(),
                };
                let _ = writeln!(
                    out,
                    "            v = catmull_rom({p0}, p1, p2, {p3}, alpha);\n        }}"
                );
            } else {
                out.push_str("            v = p1 + (p2 - p1) * alpha;\n        }\n");
            }
        }
        let post = side(self, &last.post)?;
        let _ = writeln!(out, "        else {{ v = {post}; }}");
        let _ = writeln!(
            out,
            "        v = clamp(v, vec3<f32>({lo}), vec3<f32>({hi}));",
            lo = literal(-SAMPLE_LIMIT),
            hi = literal(SAMPLE_LIMIT),
        );
        for (axis, slot) in state_axes.into_iter().enumerate() {
            if let Some(slot) = slot {
                let _ = writeln!(
                    out,
                    "        v.{} = input_value(ctx, {slot}u);",
                    axis_name(axis)
                );
            }
        }
        Ok(out)
    }

    fn scalar(
        &mut self,
        expression: &Expression,
        this: &str,
        time: &str,
        context: &str,
    ) -> Result<String, PoseProgramError> {
        match expression {
            Expression::Constant(value) => Ok(literal(value.as_number())),
            Expression::Program(_) => {
                match classify_expr(self.rig, expression, self.written_in_channels) {
                    ExprClass::Constant => Ok(literal(0.0)),
                    ExprClass::Pure(program) => {
                        let name = format!("channel_{}", self.next_function);
                        self.next_function += 1;
                        self.functions
                            .push_str(&mcrs_molang_gpu::lower(&program, &name));
                        let mut call = format!("{name}(frame.opaque_zero");
                        for input in program.inputs() {
                            let argument = match input {
                                PureInput::This => {
                                    self.reads_rest = true;
                                    this.to_owned()
                                }
                                PureInput::Query(slot) => self.query(*slot, time, context)?,
                                PureInput::Variable(slot) => self.variable(*slot, context)?,
                                _ => {
                                    return Err(PoseProgramError(format!(
                                        "{context}: a channel reads an unsupported input"
                                    )));
                                }
                            };
                            let _ = write!(call, ", {argument}");
                        }
                        call.push(')');
                        Ok(call)
                    }
                    ExprClass::State => Err(PoseProgramError(format!(
                        "{context}: a channel runs on the CPU, which the GPU pose cannot read here"
                    ))),
                }
            }
        }
    }

    fn query(
        &self,
        slot: QuerySlot,
        time: &str,
        context: &str,
    ) -> Result<String, PoseProgramError> {
        let query = self.rig.slot_query(slot);
        if query == Some(EntityQuery::AnimTime) {
            return Ok(time.to_owned());
        }
        if let Some((wgsl, _)) = query.and_then(pose_input) {
            return Ok(wgsl.to_owned());
        }
        self.inputs
            .query_value(slot)
            .map(|value| format!("input_value(ctx, {value}u)"))
            .ok_or_else(|| PoseProgramError(format!("{context}: a query that is not a pose input")))
    }

    fn variable(&self, slot: VariableSlot, context: &str) -> Result<String, PoseProgramError> {
        self.inputs
            .variable_value(slot)
            .map(|value| format!("input_value(ctx, {value}u)"))
            .ok_or_else(|| {
                PoseProgramError(format!("{context}: a variable that is not a pose input"))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity_pack::EntityPack;
    use mcrs_minecraft_entity_animation::PropertyDeclarations;

    fn make_var_rig(count: usize) -> Result<PoseProgram, PoseProgramError> {
        let mut init = Vec::new();
        let mut bones = String::new();
        let mut anim_bones = String::new();
        for i in 0..count {
            init.push(format!("\"v.p{i} = {i};\""));
            if i > 0 {
                bones.push(',');
                anim_bones.push(',');
            }
            let _ = write!(bones, "{{\"name\": \"b{i}\", \"pivot\": [0, 0, 0]}}");
            let _ = write!(
                anim_bones,
                "\"b{i}\": {{\"rotation\": [\"v.p{i} + q.life_time\", 0, 0]}}"
            );
        }
        let entity = format!(
            "{{\"minecraft:client_entity\": {{\"description\": {{\"identifier\": \"test:many\", \"geometry\": {{\"default\": \"geometry.many\"}}, \"animations\": {{\"a\": \"animation.many.a\"}}, \"scripts\": {{\"initialize\": [{}], \"animate\": [\"a\"]}}, \"render_controllers\": []}}}}}}",
            init.join(",")
        );
        let geometry = format!(
            "{{\"format_version\": \"1.12.0\", \"minecraft:geometry\": [{{\"description\": {{\"identifier\": \"geometry.many\", \"texture_width\": 16, \"texture_height\": 16}}, \"bones\": [{bones}]}}]}}"
        );
        let animations = format!(
            "{{\"format_version\": \"1.8.0\", \"animations\": {{\"animation.many.a\": {{\"loop\": true, \"bones\": {{{anim_bones}}}}}}}}}"
        );
        let pack = EntityPack::load(
            [
                ("entity/many.entity.json", entity.as_str()),
                ("geometry/many.json", geometry.as_str()),
                ("animations/many.animation.json", animations.as_str()),
            ],
            &PropertyDeclarations::default(),
        );
        assert!(pack.diagnostics.is_empty(), "{:?}", pack.diagnostics);
        let (_, entry) = pack.entity("test:many").unwrap();
        let palette: Vec<usize> = (0..entry.rig.bones.len()).collect();
        PoseProgram::generate(&entry.rig, &palette, &[])
    }

    #[test]
    fn a_rig_can_read_more_values_than_any_shipped_rig() {
        let program = make_var_rig(100).unwrap();
        assert_eq!(program.inputs.values, 101);
    }

    const GEOMETRY: &str = r#"{"format_version": "1.12.0", "minecraft:geometry": [{
        "description": {"identifier": "geometry.spinner", "texture_width": 16, "texture_height": 16},
        "bones": [{"name": "body", "pivot": [0, 0, 0]}]}]}"#;
    const CONTROLLERS: &str = r#"{"render_controllers": {"controller.render.spinner": {
        "geometry": "Geometry.default", "textures": ["Texture.default"]}}}"#;

    const FRAME_UPDATE_CASES: [(&str, &str, &str, bool); 17] = [
        (
            "tick query constant loop",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": true, "animation_length": 1.0, "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            false,
        ),
        (
            "tick query once clip",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": false, "animation_length": 1.0, "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "tick rate entry weight",
            r#"{"animate": [{"spin": "q.is_in_water"}]}"#,
            r#"{"bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            false,
        ),
        (
            "frame rate query",
            r#"{"animate": ["spin"]}"#,
            r#"{"bones": {"body": {"rotation": ["q.time_of_day * 360", 0, 0]}}}"#,
            true,
        ),
        (
            "once clip with pure expression time",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": false, "animation_length": 1.0, "anim_time_update": "q.frame_alpha", "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "hold on last frame tick query",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": "hold_on_last_frame", "animation_length": 1.0, "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            false,
        ),
        (
            "tick rate blend weight",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": true, "blend_weight": "q.is_in_water", "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            false,
        ),
        (
            "start delay",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": true, "animation_length": 1.0, "start_delay": 2.0, "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "state channel",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": true, "animation_length": 1.0, "bones": {"body": {"rotation": ["math.random(0, 5)", 0, 0]}}}"#,
            true,
        ),
        (
            "variable input",
            r#"{"pre_animation": ["v.turn = q.time_of_day;"], "animate": ["spin"]}"#,
            r#"{"loop": true, "animation_length": 1.0, "bones": {"body": {"rotation": ["v.turn * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "cpu time expression",
            r#"{"animate": ["spin"]}"#,
            r#"{"anim_time_update": "q.anim_time + q.hurt_time", "bones": {"body": {"rotation": ["q.anim_time * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "tick query once clip on the clip clock",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": false, "animation_length": 1.0, "bones": {"body": {"rotation": ["q.anim_time * 5 + q.hurt_time", 0, 0]}}}"#,
            false,
        ),
        (
            "frame rate entry weight",
            r#"{"animate": [{"spin": "q.modified_move_speed"}]}"#,
            r#"{"bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "frame rate blend weight",
            r#"{"animate": ["spin"]}"#,
            r#"{"loop": true, "blend_weight": "q.modified_move_speed", "bones": {"body": {"rotation": ["q.hurt_time * 5", 0, 0]}}}"#,
            true,
        ),
        (
            "variable set once",
            r#"{"initialize": ["v.speed = 90;"], "animate": ["spin"]}"#,
            r#"{"loop": true, "bones": {"body": {"rotation": ["q.life_time * v.speed", 0, 0]}}}"#,
            false,
        ),
        (
            "variable from a tick query",
            r#"{"pre_animation": ["v.turn = q.hurt_time;"], "animate": ["spin"]}"#,
            r#"{"loop": true, "bones": {"body": {"rotation": ["v.turn * 5", 0, 0]}}}"#,
            false,
        ),
        (
            "variable that accumulates",
            r#"{"initialize": ["v.turn = 0;"], "pre_animation": ["v.turn = v.turn + q.hurt_time;"], "animate": ["spin"]}"#,
            r#"{"loop": true, "bones": {"body": {"rotation": ["v.turn * 5", 0, 0]}}}"#,
            true,
        ),
    ];

    #[test]
    fn needs_frame_update_distinguishes_tick_only_from_frame_animated_rigs() {
        for (name, scripts, clip, expected) in FRAME_UPDATE_CASES {
            let entity = format!(
                r#"{{"minecraft:client_entity": {{"description": {{"identifier": "test:spinner",
                "geometry": {{"default": "geometry.spinner"}}, "textures": {{"default": "spinner"}},
                "animations": {{"spin": "animation.spinner.spin"}},
                "scripts": {scripts},
                "render_controllers": ["controller.render.spinner"]}}}}}}"#
            );
            let animations = format!(
                r#"{{"format_version": "1.8.0", "animations": {{"animation.spinner.spin": {clip}}}}}"#
            );
            let pack = EntityPack::load(
                [
                    ("entity/spinner.entity.json", entity.as_str()),
                    ("geometry/spinner.json", GEOMETRY),
                    ("render_controllers/spinner.json", CONTROLLERS),
                    ("animations/spinner.json", animations.as_str()),
                ],
                &PropertyDeclarations::default(),
            );
            assert!(
                pack.diagnostics.is_empty(),
                "{name}: {:?}",
                pack.diagnostics
            );
            let rig = &pack.entities[0].rig;
            let program = PoseProgram::generate(rig, &[0], &[]).unwrap();
            assert_eq!(program.inputs.needs_frame_update(rig), expected, "{name}");
        }
        assert_eq!(
            EntityQuery::HeadXRotation(Some(0)).rate(),
            Rate::EntityFrame
        );
        assert_eq!(
            EntityQuery::HeadYRotation(Some(0)).rate(),
            Rate::EntityFrame
        );
    }
}
