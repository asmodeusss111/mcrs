use mcrs_minecraft_numeric::lerp;
use mcrs_minecraft_pack_file::{DiagnosticKind, FieldCompiler, Json, JsonObject};
use mcrs_molang::{Expression, VariableSlot};

use crate::channel::key_time;

const EFFECTS: [&str; 2] = ["sound_effects", "particle_effects"];
const DEFAULT_STATE: &str = "default";

#[derive(Clone, Copy, Debug, PartialEq)]
struct CurvePoint {
    at: f32,
    value: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Curve {
    points: Vec<CurvePoint>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StateEntry {
    pub short_name: String,
    pub weight: Expression,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StateVariable {
    pub slot: VariableSlot,
    pub input: Expression,
    pub remap: Curve,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Transition {
    pub target: usize,
    pub condition: Expression,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct State {
    pub name: String,
    pub entries: Vec<StateEntry>,
    pub variables: Vec<StateVariable>,
    pub transitions: Vec<Transition>,
    pub on_entry: Option<Expression>,
    pub on_exit: Option<Expression>,
    pub blend: Curve,
    pub shortest_path: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Controller {
    pub identifier: String,
    pub initial: usize,
    pub states: Vec<State>,
}

pub(crate) struct ControllerDraft<'j> {
    controller: Controller,
    states: Vec<&'j JsonObject>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Fade {
    pub from: usize,
    pub elapsed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Running {
    pub state: usize,
    pub fade: Option<Fade>,
}

impl Curve {
    pub(crate) fn end(&self) -> f32 {
        self.points.last().map_or(0.0, |point| point.at)
    }

    pub(crate) fn value(&self, at: f32) -> Option<f32> {
        let after = self.points.partition_point(|point| point.at <= at);
        let below = after
            .checked_sub(1)
            .and_then(|index| self.points.get(index));
        match (below, self.points.get(after)) {
            (Some(a), Some(b)) => Some(lerp((at - a.at) / (b.at - a.at), a.value, b.value)),
            (Some(point), None) | (None, Some(point)) => Some(point.value),
            (None, None) => None,
        }
    }

    fn read(
        object: &JsonObject,
        compiler: &mut FieldCompiler<'_>,
        context: &str,
        key: impl Fn(&str) -> Option<f32>,
    ) -> Self {
        let mut points = Vec::with_capacity(object.len());
        for (text, value) in object.iter() {
            let value = value
                .as_f64()
                .map(|value| value as f32)
                .filter(|value| value.is_finite());
            match key(text).zip(value) {
                Some((at, value)) => points.push(CurvePoint { at, value }),
                None => content_error(
                    compiler,
                    context,
                    &format!("the curve point `{text}` is not a pair of valid numbers"),
                ),
            }
        }
        points.sort_by(|a, b| a.at.total_cmp(&b.at));
        Self { points }
    }

    fn blend(json: Option<&Json>, compiler: &mut FieldCompiler<'_>, context: &str) -> Self {
        let start = CurvePoint {
            at: 0.0,
            value: 1.0,
        };
        match json {
            None => Self::default(),
            Some(Json::Number(length)) if *length >= 0.0 && (*length as f32).is_finite() => Self {
                points: vec![
                    start,
                    CurvePoint {
                        at: *length as f32,
                        value: 0.0,
                    },
                ],
            },
            Some(Json::Object(object)) => {
                let mut curve = Self::read(object, compiler, context, key_time);
                if curve.points.first().is_some_and(|point| point.at > 0.0) {
                    curve.points.push(start);
                    curve.points.rotate_right(1);
                }
                curve
            }
            Some(_) => {
                content_error(
                    compiler,
                    context,
                    "`blend_transition` is not a number ≥ 0 or a curve",
                );
                Self::default()
            }
        }
    }
}

impl State {
    fn expressions(&self) -> impl Iterator<Item = &Expression> {
        let weights = self.entries.iter().map(|entry| &entry.weight);
        let inputs = self.variables.iter().map(|variable| &variable.input);
        let conditions = self
            .transitions
            .iter()
            .map(|transition| &transition.condition);
        weights
            .chain(inputs)
            .chain(conditions)
            .chain(&self.on_entry)
            .chain(&self.on_exit)
    }

    fn draft(
        name: &str,
        object: &JsonObject,
        compiler: &mut FieldCompiler<'_>,
        context: &str,
    ) -> Self {
        for effect in EFFECTS {
            array(object, effect, compiler, context);
        }
        let shortest_path = match object.get("blend_via_shortest_path") {
            None => false,
            Some(Json::Bool(value)) => *value,
            Some(_) => {
                content_error(compiler, context, "`blend_via_shortest_path` is not a bool");
                false
            }
        };
        Self {
            name: name.into(),
            entries: Vec::new(),
            variables: variables(object, compiler, context),
            transitions: Vec::new(),
            on_entry: script(object, "on_entry", compiler, context),
            on_exit: script(object, "on_exit", compiler, context),
            blend: Curve::blend(object.get("blend_transition"), compiler, context),
            shortest_path,
        }
    }
}

impl<'j> ControllerDraft<'j> {
    pub(crate) fn new(
        identifier: &str,
        object: &'j JsonObject,
        compiler: &mut FieldCompiler<'_>,
    ) -> Option<Self> {
        let mut states: Vec<(&str, &JsonObject)> = Vec::new();
        for (name, state) in object
            .get("states")
            .and_then(Json::as_object)
            .into_iter()
            .flat_map(JsonObject::iter)
        {
            match state.as_object() {
                Some(state) => states.push((name, state)),
                None => content_error(
                    compiler,
                    &format!("{identifier}/{name}"),
                    "a state is not an object",
                ),
            }
        }
        let initial = match object.get("initial_state") {
            None => Some(DEFAULT_STATE),
            Some(json) => json.as_str(),
        };
        let Some(initial) =
            initial.and_then(|initial| states.iter().position(|(name, _)| *name == initial))
        else {
            content_error(compiler, identifier, "the initial state does not exist");
            return None;
        };
        let (drafts, states): (Vec<State>, Vec<&JsonObject>) = states
            .into_iter()
            .map(|(name, state)| {
                let context = format!("{identifier}/{name}");
                (State::draft(name, state, compiler, &context), state)
            })
            .unzip();
        Some(Self {
            controller: Controller {
                identifier: identifier.into(),
                initial,
                states: drafts,
            },
            states,
        })
    }

    pub(crate) fn identifier(&self) -> &str {
        &self.controller.identifier
    }

    pub(crate) fn short_names(&self) -> impl Iterator<Item = String> {
        self.states
            .iter()
            .filter_map(|state| state.get("animations").and_then(Json::as_array))
            .flatten()
            .flat_map(|element| {
                let named = match element {
                    Json::String(short_name) => Some(short_name.as_str()),
                    _ => None,
                };
                let weighted = element.as_object().into_iter().flat_map(JsonObject::iter);
                named.into_iter().chain(weighted.map(|(name, _)| name))
            })
            .map(str::to_ascii_lowercase)
    }

    pub(crate) fn finish(self, compiler: &mut FieldCompiler<'_>) -> Controller {
        let Self {
            mut controller,
            states,
        } = self;
        let names: Vec<String> = controller
            .states
            .iter()
            .map(|state| state.name.clone())
            .collect();
        for (state, object) in controller.states.iter_mut().zip(states) {
            let context = format!("{}/{}", controller.identifier, state.name);
            state.entries = entries(object, compiler, &context);
            state.transitions = transitions(object, &names, compiler, &context);
        }
        controller
    }
}

impl Controller {
    pub(crate) fn fades(&self, from: usize, to: usize) -> bool {
        from != to && self.fade_length(from) > 0.0
    }

    pub(crate) fn fade_length(&self, from: usize) -> f32 {
        self.states.get(from).map_or(0.0, |state| state.blend.end())
    }

    pub(crate) fn shortest_path(&self, from: usize) -> bool {
        self.states
            .get(from)
            .is_some_and(|state| state.shortest_path)
    }

    pub(crate) fn outgoing_weight(&self, fade: Fade) -> f32 {
        self.states
            .get(fade.from)
            .and_then(|state| state.blend.value(fade.elapsed))
            .unwrap_or(0.0)
    }

    pub(crate) fn expressions(&self) -> impl Iterator<Item = &Expression> {
        self.states.iter().flat_map(State::expressions)
    }

    pub(crate) fn set_variables(&self) -> impl Iterator<Item = VariableSlot> {
        self.states
            .iter()
            .flat_map(|state| &state.variables)
            .map(|variable| variable.slot)
    }
}

impl Running {
    pub(crate) fn factor(self, controller: &Controller, state: usize) -> f32 {
        let outgoing = self
            .fade
            .map_or(0.0, |fade| controller.outgoing_weight(fade));
        if state == self.state {
            1.0 - outgoing
        } else if self.fade.is_some_and(|fade| fade.from == state) {
            outgoing
        } else {
            0.0
        }
    }
}

fn array<'a>(
    object: &'a JsonObject,
    name: &str,
    compiler: &mut FieldCompiler<'_>,
    context: &str,
) -> &'a [Json] {
    let json = object.get(name);
    let elements = json.and_then(Json::as_array);
    if json.is_some() && elements.is_none() {
        content_error(compiler, context, &format!("`{name}` is not an array"));
    }
    elements.unwrap_or_default()
}

fn entries(state: &JsonObject, compiler: &mut FieldCompiler<'_>, context: &str) -> Vec<StateEntry> {
    let mut entries = Vec::new();
    for element in array(state, "animations", compiler, context) {
        match element {
            Json::String(short_name) => entries.push(StateEntry {
                short_name: short_name.to_ascii_lowercase(),
                weight: FieldCompiler::constant(1.0),
            }),
            Json::Object(object) => {
                for (short_name, weight) in object.iter() {
                    entries.push(StateEntry {
                        short_name: short_name.to_ascii_lowercase(),
                        weight: compiler
                            .compile(weight, &format!("{context}/animations/{short_name}")),
                    });
                }
            }
            _ => content_error(
                compiler,
                context,
                "an element of `animations` is not a short name or an object",
            ),
        }
    }
    entries
}

fn transitions(
    state: &JsonObject,
    names: &[String],
    compiler: &mut FieldCompiler<'_>,
    context: &str,
) -> Vec<Transition> {
    let mut transitions = Vec::new();
    for element in array(state, "transitions", compiler, context) {
        let mut pairs = element.as_object().into_iter().flat_map(JsonObject::iter);
        let (Some((name, condition)), None) = (pairs.next(), pairs.next()) else {
            content_error(
                compiler,
                context,
                "an element of `transitions` is not an object with one key",
            );
            continue;
        };
        let Some(target) = names.iter().position(|held| *held == name) else {
            content_error(
                compiler,
                context,
                &format!("a transition names the state `{name}`, which does not exist"),
            );
            continue;
        };
        transitions.push(Transition {
            target,
            condition: compiler.compile(condition, &format!("{context}/transitions/{name}")),
        });
    }
    transitions
}

fn variables(
    state: &JsonObject,
    compiler: &mut FieldCompiler<'_>,
    context: &str,
) -> Vec<StateVariable> {
    let json = state.get("variables");
    let object = json.and_then(Json::as_object);
    if json.is_some() && object.is_none() {
        content_error(compiler, context, "`variables` is not an object");
    }
    let mut variables = Vec::new();
    for (name, value) in object.into_iter().flat_map(JsonObject::iter) {
        let context = format!("{context}/variables/{name}");
        let Some(input) = value.as_object().and_then(|value| value.get("input")) else {
            content_error(compiler, &context, "a variable has no `input`");
            continue;
        };
        let declaration = compiler.compile_script(&["variable.", name, " = 0;"], &context);
        let [slot] = declaration.accesses().variables_written[..] else {
            content_error(compiler, &context, "the key does not name a variable");
            continue;
        };
        let remap = match value.as_object().and_then(|value| value.get("remap_curve")) {
            None => Curve::default(),
            Some(Json::Object(curve)) => Curve::read(curve, compiler, &context, |key| {
                key.trim()
                    .parse::<f32>()
                    .ok()
                    .filter(|value| value.is_finite())
            }),
            Some(_) => {
                content_error(compiler, &context, "`remap_curve` is not an object");
                Curve::default()
            }
        };
        variables.push(StateVariable {
            slot,
            input: compiler.compile(input, &context),
            remap,
        });
    }
    variables
}

fn script(
    state: &JsonObject,
    name: &str,
    compiler: &mut FieldCompiler<'_>,
    context: &str,
) -> Option<Expression> {
    let mut entries = Vec::new();
    for element in array(state, name, compiler, context) {
        match element.as_str() {
            Some(entry) => entries.push(entry),
            None => content_error(
                compiler,
                context,
                &format!("an element of `{name}` is not a string"),
            ),
        }
    }
    (!entries.is_empty()).then(|| compiler.compile_script(&entries, &format!("{context}/{name}")))
}

fn content_error(compiler: &mut FieldCompiler<'_>, context: &str, message: &str) {
    compiler.report(DiagnosticKind::ContentError, context, message);
}
