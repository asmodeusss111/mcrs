use core::ops::Range;
use std::collections::VecDeque;

use mcrs_minecraft_pack_file::{ClientEntityFile, DiagnosticKind, FieldCompiler};
use mcrs_molang::Expression;

use crate::clip::Clip;
use crate::clip_library::ClipLibrary;
use crate::controller::{Controller, ControllerDraft, StateEntry};
use crate::controller_library::ControllerLibrary;

const MAX_PLAY_NODES: usize = 1024;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntryState {
    pub controller: usize,
    pub state: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AnimateTarget {
    Clip(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimateEntry {
    pub short_name: String,
    pub weight: Expression,
    pub target: AnimateTarget,
    pub state: Option<EntryState>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayEntry {
    Clip(usize),
    Controller(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct StatePlay {
    pub entries: Vec<PlayEntry>,
    pub clips: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ControllerInstance {
    pub controller: usize,
    pub weight: Expression,
    pub parent: Option<EntryState>,
    pub states: Vec<StatePlay>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PlayTree {
    pub entries: Vec<PlayEntry>,
    pub controllers: Vec<Controller>,
    pub instances: Vec<ControllerInstance>,
    pub depth: usize,
}

#[derive(Clone, Copy)]
enum Target {
    Clip(usize),
    Controller(usize),
}

pub(crate) struct CompiledPlay {
    pub bones: Vec<String>,
    pub clips: Vec<Clip>,
    pub animate: Vec<AnimateEntry>,
    pub tree: PlayTree,
}

#[derive(Clone, Copy, Default)]
struct CutLimits {
    nodes: bool,
    depth: bool,
}

pub(crate) struct PlayTreeBuilder<'a, 'c> {
    definition: &'a ClientEntityFile,
    clip_library: &'a ClipLibrary,
    controller_library: &'a ControllerLibrary,
    compiler: &'a mut FieldCompiler<'c>,
    reported: CutLimits,
    bones: Vec<String>,
    clips: Vec<Clip>,
    animate: Vec<AnimateEntry>,
    tree: PlayTree,
    path: Vec<usize>,
}

impl PlayTree {
    pub(crate) fn expressions(&self) -> impl Iterator<Item = &Expression> {
        let weights = self.instances.iter().map(|instance| &instance.weight);
        self.controllers
            .iter()
            .flat_map(Controller::expressions)
            .chain(weights)
    }
}

impl ControllerInstance {
    pub(crate) fn state(&self, state: usize) -> &[PlayEntry] {
        self.states
            .get(state)
            .map_or(&[], |state| state.entries.as_slice())
    }

    pub(crate) fn clips(&self, state: usize) -> Range<usize> {
        self.states
            .get(state)
            .map_or(0..0, |state| state.clips.clone())
    }
}

impl<'a, 'c> PlayTreeBuilder<'a, 'c> {
    pub(crate) fn new(
        definition: &'a ClientEntityFile,
        clip_library: &'a ClipLibrary,
        controller_library: &'a ControllerLibrary,
        compiler: &'a mut FieldCompiler<'c>,
        controllers: Vec<Controller>,
    ) -> Self {
        Self {
            definition,
            clip_library,
            controller_library,
            compiler,
            reported: CutLimits::default(),
            bones: Vec::new(),
            clips: Vec::new(),
            animate: Vec::with_capacity(definition.scripts.animate.len()),
            tree: PlayTree {
                controllers,
                ..PlayTree::default()
            },
            path: Vec::new(),
        }
    }

    pub(crate) fn build(mut self) -> CompiledPlay {
        for item in &self.definition.scripts.animate {
            let context = format!(
                "{}/scripts/animate/{}",
                self.definition.identifier, item.short_name
            );
            let Some(target) = self.resolve(&item.short_name, &context) else {
                continue;
            };
            let weight = match &item.weight {
                Some(json) => self.compiler.compile(json, &context),
                None => FieldCompiler::constant(1.0),
            };
            let entry = self.add(&item.short_name, target, weight, None, &context);
            self.tree.entries.extend(entry);
        }
        CompiledPlay {
            bones: self.bones,
            clips: self.clips,
            animate: self.animate,
            tree: self.tree,
        }
    }

    fn add(
        &mut self,
        short_name: &str,
        target: Target,
        weight: Expression,
        state: Option<EntryState>,
        context: &str,
    ) -> Option<PlayEntry> {
        if self.is_full() {
            self.report_full(context);
            return None;
        }
        match target {
            Target::Clip(clip) => {
                self.animate.push(AnimateEntry {
                    short_name: short_name.into(),
                    weight,
                    target: AnimateTarget::Clip(clip),
                    state,
                });
                Some(PlayEntry::Clip(self.animate.len() - 1))
            }
            Target::Controller(controller) => {
                if self.path.contains(&controller) {
                    self.compiler.report(
                        DiagnosticKind::ContentError,
                        context,
                        "a controller names a controller that contains it",
                    );
                    return None;
                }
                if self.path.len() >= MAX_DEPTH {
                    if !core::mem::replace(&mut self.reported.depth, true) {
                        self.compiler.report(
                            DiagnosticKind::ContentError,
                            context,
                            format!(
                                "the client entity `{}` nests controllers deeper than {MAX_DEPTH}; the client ignores the entries below",
                                self.definition.identifier
                            ),
                        );
                    }
                    return None;
                }
                let instance = self.tree.instances.len();
                self.tree.instances.push(ControllerInstance {
                    controller,
                    weight,
                    parent: state,
                    states: Vec::new(),
                });
                self.path.push(controller);
                self.tree.depth = self.tree.depth.max(self.path.len());
                self.add_states(instance, controller);
                self.path.pop();
                Some(PlayEntry::Controller(instance))
            }
        }
    }

    fn is_full(&self) -> bool {
        self.animate.len() + self.tree.instances.len() >= MAX_PLAY_NODES
    }

    fn report_full(&mut self, context: &str) {
        if !core::mem::replace(&mut self.reported.nodes, true) {
            self.compiler.report(
                DiagnosticKind::ContentError,
                context,
                format!(
                    "the client entity `{}` has more than {MAX_PLAY_NODES} play entries and controller instances; the client ignores the rest",
                    self.definition.identifier
                ),
            );
        }
    }

    fn state_entry(
        &self,
        controller: usize,
        state: usize,
        entry: usize,
    ) -> Option<(String, &StateEntry)> {
        let held = self.tree.controllers.get(controller)?;
        let state = held.states.get(state)?;
        let entry = state.entries.get(entry)?;
        let context = format!(
            "{}/{}/{}/animations/{}",
            self.definition.identifier, held.identifier, state.name, entry.short_name
        );
        Some((context, entry))
    }

    fn add_states(&mut self, instance: usize, controller: usize) {
        let states = self
            .tree
            .controllers
            .get(controller)
            .map_or(0, |held| held.states.len());
        for state in 0..states {
            let first = self.animate.len();
            let mut entries = Vec::new();
            for entry in 0.. {
                let Some((context, held)) = self.state_entry(controller, state, entry) else {
                    break;
                };
                if self.is_full() {
                    self.report_full(&context);
                    break;
                }
                let held = held.clone();
                let Some(target) = self.resolve(&held.short_name, &context) else {
                    continue;
                };
                let at = EntryState {
                    controller: instance,
                    state,
                };
                entries.extend(self.add(&held.short_name, target, held.weight, Some(at), &context));
            }
            let clips = first..self.animate.len();
            if let Some(held) = self.tree.instances.get_mut(instance) {
                held.states.push(StatePlay { entries, clips });
            }
        }
    }

    fn resolve(&mut self, short_name: &str, context: &str) -> Option<Target> {
        let Some(identifier) = self.definition.animation(short_name) else {
            self.compiler.report(
                DiagnosticKind::ContentError,
                context,
                "the short name is not in `animations`",
            );
            return None;
        };
        let clips = &mut self.clips;
        if let Some(index) = clips.iter().position(|clip| clip.identifier == identifier) {
            return Some(Target::Clip(index));
        }
        if let Some(object) = self.clip_library.get(identifier) {
            let bones = &mut self.bones;
            let clip = Clip::compile(identifier, object, self.compiler, |bone| {
                intern(bones, bone)
            });
            clips.push(clip);
            return Some(Target::Clip(clips.len() - 1));
        }
        if let Some(index) = self
            .tree
            .controllers
            .iter()
            .position(|controller| controller.identifier == identifier)
        {
            return Some(Target::Controller(index));
        }
        if self.controller_library.get(identifier).is_some() {
            return None;
        }
        self.compiler.report(
            DiagnosticKind::ContentError,
            context,
            format!("no clip or controller has this identifier: {identifier}"),
        );
        None
    }
}

pub(crate) fn compile_controllers(
    definition: &ClientEntityFile,
    clip_library: &ClipLibrary,
    controller_library: &ControllerLibrary,
    compiler: &mut FieldCompiler<'_>,
) -> Vec<Controller> {
    let mut drafts: Vec<ControllerDraft<'_>> = Vec::new();
    let mut failed: Vec<&str> = Vec::new();
    let mut names: VecDeque<String> = definition
        .scripts
        .animate
        .iter()
        .map(|item| item.short_name.clone())
        .collect();
    while let Some(name) = names.pop_front() {
        let Some(identifier) = definition.animation(&name) else {
            continue;
        };
        if clip_library.get(identifier).is_some()
            || failed.contains(&identifier)
            || drafts.iter().any(|draft| draft.identifier() == identifier)
        {
            continue;
        }
        let Some(object) = controller_library.get(identifier) else {
            continue;
        };
        match ControllerDraft::new(identifier, object, compiler) {
            Some(draft) => {
                names.extend(draft.short_names());
                drafts.push(draft);
            }
            None => failed.push(identifier),
        }
    }
    drafts
        .into_iter()
        .map(|draft| draft.finish(compiler))
        .collect()
}

fn intern(bones: &mut Vec<String>, name: &str) -> usize {
    if let Some(index) = bones.iter().position(|bone| bone == name) {
        return index;
    }
    bones.push(name.into());
    bones.len() - 1
}
