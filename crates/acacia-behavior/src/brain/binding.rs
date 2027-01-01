//! Binding a graph to what answers its leaves: the brain's own leaves and
//! task types, and the engine's tasks.

use std::sync::Arc;

use acacia_core::AssetRef;
use acacia_script_host::ctx::{Assets, ScriptCtx};
use acacia_script_host::engine::undeclared_write;

use super::error::{AgentBrainError, BehaviorContractError};
use super::execution::bind_engine_tasks;
use super::leaves::{Leaf, LeafProvider, LeafTable};
use super::task::{BehaviorTaskRegistry, TaskFactory};
use crate::BehaviorGraph;
use crate::engine::{NATIVE_TASK_PREFIX, NativeTaskBindings};
use crate::typed_task::{BehaviorBindingProblem, BehaviorBindingProblemKind, TaskConfig};

/// How the leaf at one index of a graph is answered.
pub(super) enum Binding<L> {
    Leaf(Leaf<L>),
    Task(TaskFactory),
    /// The host answers it; the brain never sees it.
    Engine,
}

impl<L> Clone for Binding<L> {
    fn clone(&self) -> Self {
        match self {
            Self::Leaf(leaf) => Self::Leaf(*leaf),
            Self::Task(factory) => Self::Task(Arc::clone(factory)),
            Self::Engine => Self::Engine,
        }
    }
}

/// A graph bound to what answers its leaves.
pub(super) struct BoundGraph<L> {
    pub(super) asset: Arc<BehaviorGraph>,
    pub(super) bindings: Vec<Binding<L>>,
    /// The host's part, until an execution or a swap takes it.
    pub(super) engine_tasks: NativeTaskBindings,
    /// The components each engine task writes, by leaf index.
    engine_writes: Vec<(u32, &'static str)>,
}

impl<L: LeafProvider> BoundGraph<L> {
    /// Binds every leaf `asset` requires, or names every one it cannot bind.
    pub(super) fn bind(
        cx: &ScriptCtx<'_>,
        graph: AssetRef<BehaviorGraph>,
        asset: Arc<BehaviorGraph>,
    ) -> Result<Self, AgentBrainError> {
        let mut table = LeafTable::new();
        L::bind_leaves(&mut table);
        let mut registry = BehaviorTaskRegistry::default();
        L::register_task_types(&mut registry);
        if let Some(id) = registry.duplicate() {
            return Err(AgentBrainError::DuplicateTaskType(id.to_string()));
        }
        let asset_type = |asset| Assets::get_catalog_type(cx, asset).map_err(|error| error.to_string());
        let mut problems = Vec::new();
        let mut bindings = Vec::with_capacity(asset.required_leaves().len());
        for requirement in asset.required_leaves() {
            let name = requirement.name();
            let binding = match requirement.config() {
                Some(_) if name.starts_with(NATIVE_TASK_PREFIX) => Some(Binding::Engine),
                Some(bytes) => {
                    let config = TaskConfig::decode(bytes).ok_or_else(|| AgentBrainError::GraphUnavailable {
                        graph,
                        reason: format!("typed task node '{name}' carries configuration the runtime cannot read"),
                    })?;
                    match registry.get(name) {
                        Some(task_type) => task_type.bind(&config, &asset_type, &mut problems).map(Binding::Task),
                        None => {
                            let message = format!("Task type '{name}' is not registered.");
                            let kind = BehaviorBindingProblemKind::MissingTaskType;
                            problems.push(BehaviorBindingProblem::new(kind, name, None, message));
                            None
                        }
                    }
                }
                None => match table.get(name, requirement.kind()) {
                    Some(leaf) => Some(Binding::Leaf(leaf)),
                    None => {
                        let message = format!(
                            "{:?} '{name}' is not defined; declare it in the `#[behavior_leaves]` impl of the brain's \
                             leaves, or assign a graph that matches this brain.",
                            requirement.kind()
                        );
                        let kind = BehaviorBindingProblemKind::MissingLeaf;
                        problems.push(BehaviorBindingProblem::new(kind, name, None, message));
                        None
                    }
                },
            };
            bindings.extend(binding);
        }
        let engine_tasks = bind_engine_tasks(cx, &asset, &asset_type).unwrap_or_else(|refused| {
            problems.extend(refused.into_problems());
            NativeTaskBindings::default()
        });
        let bound = Self {
            asset,
            bindings,
            engine_writes: engine_tasks.writes().collect(),
            engine_tasks,
        };
        problems.extend(bound.undeclared_writes(cx));
        if problems.is_empty() {
            Ok(bound)
        } else {
            Err(bound.refuse(problems))
        }
    }

    /// Refuses a script whose declared access leaves out a component one of
    /// the graph's engine tasks writes. A lifecycle callback has the whole
    /// world, so a graph bound there meets the declaration only here, when a
    /// frame callback runs it.
    pub(super) fn require_declared_writes(&self, cx: &ScriptCtx<'_>) -> Result<(), AgentBrainError> {
        let problems: Vec<_> = self.undeclared_writes(cx).collect();
        if problems.is_empty() {
            Ok(())
        } else {
            Err(self.refuse(problems))
        }
    }

    fn undeclared_writes<'a>(&'a self, cx: &'a ScriptCtx<'_>) -> impl Iterator<Item = BehaviorBindingProblem> + 'a {
        self.engine_writes
            .iter()
            .filter(|(_, component)| undeclared_write(cx, component))
            .map(|&(leaf, component)| {
                let name = self.asset.required_leaves()[leaf as usize].name();
                let message = format!(
                    "Engine task '{name}' writes component '{component}', which the script does not declare; add \
                     `write({component})` to its `#[script(access(..))]`."
                );
                BehaviorBindingProblem::new(BehaviorBindingProblemKind::UndeclaredWrite, name, None, message)
            })
    }

    fn refuse(&self, problems: Vec<BehaviorBindingProblem>) -> AgentBrainError {
        BehaviorContractError::new(std::any::type_name::<L>(), Arc::clone(&self.asset), problems).into()
    }
}
