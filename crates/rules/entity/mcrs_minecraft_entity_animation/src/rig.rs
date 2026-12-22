use mcrs_minecraft_pack_file::{
    ClientEntityFile, DiagnosticKind, FieldCompiler, PackDiagnostic, SCALE_FIELDS,
};
use mcrs_molang::{
    Accesses, Expression, QueryRegistry, QuerySlot, Rate, VariableLayout, VariableSlot,
};

use crate::clip::Clip;
use crate::clip_library::ClipLibrary;
use crate::controller::Controller;
use crate::controller_library::ControllerLibrary;
use crate::entity_query::EntityQuery;
use crate::play_tree::{
    AnimateEntry, AnimateTarget, CompiledPlay, ControllerInstance, PlayTree, PlayTreeBuilder,
    compile_controllers,
};
use crate::property::PropertyDeclarations;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct HostQuery {
    pub slot: QuerySlot,
    pub query: EntityQuery,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct QueryBindings {
    pub host: Vec<HostQuery>,
    pub delta_time: Option<QuerySlot>,
    pub anim_time: Option<QuerySlot>,
    pub key_frame_lerp_time: Option<QuerySlot>,
    pub all_animations_finished: Option<QuerySlot>,
    pub any_animation_finished: Option<QuerySlot>,
    pub count: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Evaluation {
    EveryFrame,
    OnChange {
        queries: Vec<QuerySlot>,
        variables: Vec<VariableSlot>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Script {
    pub expressions: Vec<Expression>,
    pub evaluation: Evaluation,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    pub identifier: String,
    pub bones: Vec<String>,
    pub clips: Vec<Clip>,
    pub animate: Vec<AnimateEntry>,
    pub(crate) tree: PlayTree,
    pub(crate) initialize: Option<Expression>,
    pub(crate) pre_animation: Option<Script>,
    pub(crate) scale: Script,
    pub(crate) weights: Evaluation,
    pub(crate) layout: VariableLayout,
    pub(crate) queries: QueryBindings,
}

impl Rig {
    pub fn compile(
        definition: &ClientEntityFile,
        clip_library: &ClipLibrary,
        controller_library: &ControllerLibrary,
        properties: &PropertyDeclarations,
        diagnostics: &mut Vec<PackDiagnostic>,
    ) -> Self {
        let mut registry = EntityQuery::registry(properties);
        let mut layout = VariableLayout::new();
        let mut compiler =
            FieldCompiler::new(&mut registry, &mut layout, diagnostics).with_random_stream();
        let identifier = definition.identifier.as_str();
        let scripts = &definition.scripts;
        let initialize = (!scripts.initialize.is_empty()).then(|| {
            let entries: Vec<&str> = scripts.initialize.iter().map(String::as_str).collect();
            let context = format!("{identifier}/scripts/initialize");
            compiler.compile_script(&entries, &context)
        });
        let pre_animation = (!scripts.pre_animation.is_empty()).then(|| {
            let entries: Vec<&str> = scripts.pre_animation.iter().map(String::as_str).collect();
            let context = format!("{identifier}/scripts/pre_animation");
            compiler.compile_script(&entries, &context)
        });
        let controllers =
            compile_controllers(definition, clip_library, controller_library, &mut compiler);
        let scale: Vec<Expression> = scripts
            .scale
            .iter()
            .zip(SCALE_FIELDS)
            .map(|(json, name)| match json {
                Some(json) => compiler.compile(json, &format!("{identifier}/scripts/{name}")),
                None => FieldCompiler::constant(1.0),
            })
            .collect();
        let CompiledPlay {
            bones,
            clips,
            animate,
            tree,
        } = PlayTreeBuilder::new(
            definition,
            clip_library,
            controller_library,
            &mut compiler,
            controllers,
        )
        .build();
        let pre_animation =
            pre_animation.map(|expression| Script::new(&compiler, vec![expression]));
        let scale = Script::new(&compiler, scale);
        let weights = weights_evaluation(&compiler, &animate, &clips, &tree);
        let queries = bindings(&registry, properties);
        let rig = Self {
            identifier: identifier.into(),
            bones,
            clips,
            animate,
            tree,
            initialize,
            pre_animation,
            scale,
            weights,
            layout,
            queries,
        };
        let approximate = rig.approximate_controllers();
        if !approximate.is_empty() {
            diagnostics.push(PackDiagnostic::new(
                DiagnosticKind::Unsupported,
                identifier,
                format!(
                    "the GPU pose approximates the cross-fade of {}",
                    approximate.join(", ")
                ),
            ));
        }
        rig
    }

    #[must_use]
    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones
            .iter()
            .position(|bone| bone.eq_ignore_ascii_case(name))
    }

    #[must_use]
    pub fn entry(&self, short_name: &str) -> Option<usize> {
        self.animate.iter().position(|entry| {
            entry.state.is_none() && entry.short_name.eq_ignore_ascii_case(short_name)
        })
    }

    #[must_use]
    pub fn layout(&self) -> &VariableLayout {
        &self.layout
    }

    #[must_use]
    pub fn slot_query(&self, slot: QuerySlot) -> Option<EntityQuery> {
        let bindings = &self.queries;
        if bindings.delta_time == Some(slot) {
            return Some(EntityQuery::DeltaTime);
        }
        if bindings.anim_time == Some(slot) {
            return Some(EntityQuery::AnimTime);
        }
        if bindings.key_frame_lerp_time == Some(slot) {
            return Some(EntityQuery::KeyFrameLerpTime);
        }
        if bindings.all_animations_finished == Some(slot) {
            return Some(EntityQuery::AllAnimationsFinished);
        }
        if bindings.any_animation_finished == Some(slot) {
            return Some(EntityQuery::AnyAnimationFinished);
        }
        bindings
            .host
            .iter()
            .find(|host| host.slot == slot)
            .map(|host| host.query)
    }

    #[must_use]
    pub fn changes_only_on_ticks(&self, expression: &Expression) -> bool {
        let accesses = expression.accesses();
        !accesses.draws_random
            && self.inputs_change_only_on_ticks(&accesses.queries_read, &accesses.variables_read)
    }

    #[must_use]
    pub fn variable_changes_only_on_ticks(&self, slot: VariableSlot) -> bool {
        let writes =
            |expression: &Expression| expression.accesses().variables_written.contains(&slot);
        let mut set = self
            .tree
            .controllers
            .iter()
            .flat_map(Controller::set_variables);
        if self.playback_expressions().any(writes) || set.any(|held| held == slot) {
            return false;
        }
        let Some(script) = &self.pre_animation else {
            return true;
        };
        if !script.expressions.iter().any(writes) {
            return true;
        }
        match &script.evaluation {
            Evaluation::EveryFrame => false,
            Evaluation::OnChange { queries, variables } => {
                self.inputs_change_only_on_ticks(queries, variables)
            }
        }
    }

    #[must_use]
    pub fn controllers_change_only_on_ticks(&self) -> bool {
        self.instances().all(|(controller, instance)| {
            controller
                .states
                .iter()
                .all(|state| state.transitions.is_empty())
                && self.changes_only_on_ticks(&instance.weight)
        })
    }

    #[must_use]
    pub fn fade_is_weighted_sum(&self, controller: usize) -> bool {
        self.instances()
            .nth(controller)
            .is_none_or(|(controller, instance)| self.is_weighted_sum(controller, instance))
    }

    fn is_weighted_sum(&self, controller: &Controller, instance: &ControllerInstance) -> bool {
        controller.states.iter().enumerate().all(|(from, state)| {
            state
                .transitions
                .iter()
                .map(|transition| transition.target)
                .filter(|to| controller.fades(from, *to))
                .all(|to| self.states_add(instance, [from, to], state.shortest_path))
        })
    }

    fn states_add(
        &self,
        instance: &ControllerInstance,
        states: [usize; 2],
        shortest_path: bool,
    ) -> bool {
        let clip_bones = || {
            states
                .into_iter()
                .flat_map(|state| instance.clips(state))
                .filter_map(|entry| self.entry_clip(entry))
                .flat_map(|clip| clip.bones.iter().map(move |bone| (clip, bone)))
        };
        let mut scaled = vec![false; self.bones.len()];
        clip_bones().all(|(clip, bone)| {
            let scales_again = bone.scale.is_some()
                && scaled
                    .get_mut(bone.bone)
                    .is_some_and(|held| core::mem::replace(held, true));
            !(clip.override_previous
                || scales_again
                || (shortest_path && bone.rotation.is_some())
                || bone.expressions().any(|value| value.accesses().reads_this))
        })
    }

    fn approximate_controllers(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self
            .instances()
            .filter(|(controller, instance)| !self.is_weighted_sum(controller, instance))
            .map(|(controller, _)| controller.identifier.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    fn instances(&self) -> impl Iterator<Item = (&Controller, &ControllerInstance)> {
        self.tree.instances.iter().filter_map(|instance| {
            Some((self.tree.controllers.get(instance.controller)?, instance))
        })
    }

    pub(crate) fn entry_clip(&self, entry: usize) -> Option<&Clip> {
        let AnimateTarget::Clip(clip) = self.animate.get(entry)?.target;
        self.clips.get(clip)
    }

    fn inputs_change_only_on_ticks(
        &self,
        queries: &[QuerySlot],
        variables: &[VariableSlot],
    ) -> bool {
        queries.iter().all(|slot| {
            self.slot_query(*slot)
                .is_some_and(|query| query.rate() == Rate::EntityTick)
        }) && variables
            .iter()
            .all(|slot| self.variable_changes_only_on_ticks(*slot))
    }

    fn playback_expressions(&self) -> impl Iterator<Item = &Expression> {
        let weights = self.animate.iter().map(|entry| &entry.weight);
        let clips = self
            .clips
            .iter()
            .flat_map(|clip| clip.play_expressions().chain(clip.channel_expressions()));
        self.scale
            .expressions
            .iter()
            .chain(weights)
            .chain(clips)
            .chain(self.tree.expressions())
    }
}

fn bindings(registry: &QueryRegistry, properties: &PropertyDeclarations) -> QueryBindings {
    let mut bindings = QueryBindings {
        count: registry.slot_count(),
        ..QueryBindings::default()
    };
    for (slot, key) in registry.slots() {
        let Some(declaration) = registry.declaration(key.declaration) else {
            continue;
        };
        let Some(query) =
            EntityQuery::from_declaration(&declaration.name, &key.arguments, properties)
        else {
            continue;
        };
        match query {
            EntityQuery::DeltaTime => bindings.delta_time = Some(slot),
            EntityQuery::AnimTime => bindings.anim_time = Some(slot),
            EntityQuery::KeyFrameLerpTime => bindings.key_frame_lerp_time = Some(slot),
            EntityQuery::AllAnimationsFinished => bindings.all_animations_finished = Some(slot),
            EntityQuery::AnyAnimationFinished => bindings.any_animation_finished = Some(slot),
            query if query.is_animation_supplied() => {}
            query => bindings.host.push(HostQuery { slot, query }),
        }
    }
    bindings
}

fn weights_evaluation(
    compiler: &FieldCompiler<'_>,
    animate: &[AnimateEntry],
    clips: &[Clip],
    tree: &PlayTree,
) -> Evaluation {
    let plain = animate.iter().filter(|entry| entry.state.is_none());
    let evaluation = Evaluation::of(compiler, plain.map(|entry| &entry.weight));
    let Evaluation::OnChange { variables, .. } = &evaluation else {
        return evaluation;
    };
    let changes_between_weights = clips
        .iter()
        .flat_map(Clip::play_expressions)
        .chain(tree.expressions())
        .chain(animate.iter().map(|entry| &entry.weight))
        .flat_map(|expression| expression.accesses().variables_written.iter().copied())
        .chain(tree.controllers.iter().flat_map(Controller::set_variables))
        .any(|slot| variables.contains(&slot));
    if changes_between_weights {
        Evaluation::EveryFrame
    } else {
        evaluation
    }
}

impl Evaluation {
    fn of<'a>(
        compiler: &FieldCompiler<'_>,
        expressions: impl IntoIterator<Item = &'a Expression>,
    ) -> Self {
        let mut accesses = Accesses::default();
        for expression in expressions {
            accesses.merge(expression.accesses());
        }
        if accesses.draws_random
            || accesses.reads_own_write()
            || compiler.has_other_writer(&accesses)
        {
            Self::EveryFrame
        } else {
            Self::OnChange {
                queries: accesses.queries_read,
                variables: accesses.variables_read,
            }
        }
    }
}

impl Script {
    fn new(compiler: &FieldCompiler<'_>, expressions: Vec<Expression>) -> Self {
        Self {
            evaluation: Evaluation::of(compiler, &expressions),
            expressions,
        }
    }
}
