//! The native task types a world runs, and the binding of a graph's typed
//! task nodes to them.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::AssetId;
use acacia_core::engine::playback_owner_from_raw;
use acacia_core::playback::PlaybackOwner;
use acacia_ecs::Resource;

use super::NATIVE_TASK_PREFIX;
use super::task::{NativeTaskFactory, NativeTaskType};
use crate::BehaviorGraph;
use crate::typed_task::{BehaviorBindingProblem, BehaviorBindingProblemKind, BehaviorTaskTypeError, TaskConfig};

/// Playback owners a native task issues have the top bit set, apart from
/// owner ids a game picks itself.
const OWNER_SPACE: u64 = 1 << 63;

/// The native task types of one world. `BehaviorPlugin` inserts it empty;
/// the plugins that implement engine tasks register their types into it.
#[derive(Default)]
pub struct NativeTaskSet {
    types: BTreeMap<String, NativeTaskType>,
    last_owner: AtomicU64,
}

impl Resource for NativeTaskSet {}

impl NativeTaskSet {
    /// Registers a declared native task type.
    pub fn register(&mut self, task_type: NativeTaskType) -> Result<(), BehaviorTaskTypeError> {
        if self.types.contains_key(task_type.id()) {
            return Err(BehaviorTaskTypeError::DuplicateTaskType(task_type.id().to_string()));
        }
        self.types.insert(task_type.id().to_string(), task_type);
        Ok(())
    }

    /// Whether no native task type is registered.
    pub fn is_empty(&self) -> bool {
        self.types.is_empty()
    }

    /// A playback owner no other call on this world returns. Execution ids
    /// are per brain, so two brains on one animator could collide on them.
    pub fn issue_owner(&self) -> PlaybackOwner {
        let next = self.last_owner.fetch_add(1, Ordering::Relaxed) + 1;
        playback_owner_from_raw(OWNER_SPACE | next)
    }

    /// Binds every typed task node of `graph` whose task id is under
    /// `acacia.`, or names every problem found, in the graph's leaf order.
    /// `asset_type` finds the catalog type an asset field's value has.
    pub fn bind(
        &self,
        graph: &BehaviorGraph,
        asset_type: &dyn Fn(AssetId) -> Result<String, String>,
    ) -> Result<NativeTaskBindings, NativeTaskBindError> {
        let mut problems = Vec::new();
        let mut tasks = Vec::new();
        let mut writes = Vec::new();
        for (index, requirement) in (0_u32..).zip(graph.required_leaves()) {
            let name = requirement.name();
            let Some(bytes) = requirement.config().filter(|_| name.starts_with(NATIVE_TASK_PREFIX)) else {
                continue;
            };
            let Some(config) = TaskConfig::decode(bytes) else {
                let message = format!("Typed task node '{name}' carries configuration the runtime cannot read.");
                let kind = BehaviorBindingProblemKind::IncompatibleValue;
                problems.push(BehaviorBindingProblem::new(kind, name, None, message));
                continue;
            };
            match self.types.get(name) {
                Some(task_type) => {
                    let factory = task_type.bind(&config, asset_type, &mut problems);
                    tasks.extend(factory.map(|factory| (index, factory)));
                    writes.extend(task_type.writes().iter().map(|component| (index, *component)));
                }
                None => {
                    let message =
                        format!("Task type '{name}' is not registered; no engine package of this game has it.");
                    let kind = BehaviorBindingProblemKind::MissingTaskType;
                    problems.push(BehaviorBindingProblem::new(kind, name, None, message));
                }
            }
        }
        if problems.is_empty() {
            Ok(NativeTaskBindings { tasks, writes })
        } else {
            Err(NativeTaskBindError { problems })
        }
    }
}

impl fmt::Debug for NativeTaskSet {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NativeTaskSet")
            .field("types", &self.types.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

/// The native tasks one graph binds: the factory of the task type bound at
/// each native leaf index.
#[derive(Clone, Default)]
pub struct NativeTaskBindings {
    tasks: Vec<(u32, NativeTaskFactory)>,
    writes: Vec<(u32, &'static str)>,
}

impl NativeTaskBindings {
    /// The components the bound tasks write, by leaf index and component
    /// name, for a host that checks them against what its script declares.
    pub fn writes(&self) -> impl Iterator<Item = (u32, &'static str)> + '_ {
        self.writes.iter().copied()
    }

    pub(crate) fn factory(&self, index: u32) -> Option<&NativeTaskFactory> {
        self.tasks
            .iter()
            .find_map(|(leaf, factory)| (*leaf == index).then_some(factory))
    }
}

impl fmt::Debug for NativeTaskBindings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let leaves: Vec<u32> = self.tasks.iter().map(|(leaf, _)| *leaf).collect();
        formatter
            .debug_struct("NativeTaskBindings")
            .field("leaves", &leaves)
            .field("writes", &self.writes)
            .finish()
    }
}

/// Why a graph's typed task nodes cannot bind to the world's native task
/// types: a node names an unregistered type, or carries configuration its
/// type refuses. The message names every problem, in the graph's leaf order.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{}", self.message())]
pub struct NativeTaskBindError {
    problems: Vec<BehaviorBindingProblem>,
}

impl NativeTaskBindError {
    #[cfg(test)]
    pub(crate) fn problems(&self) -> &[BehaviorBindingProblem] {
        &self.problems
    }

    /// The problems, for a host that reports them with those of its own leaves.
    #[cfg(feature = "native-scripts")]
    pub(crate) fn into_problems(self) -> Vec<BehaviorBindingProblem> {
        self.problems
    }

    fn message(&self) -> String {
        let details: Vec<&str> = self.problems.iter().map(|problem| problem.message.as_str()).collect();
        format!("Behavior graph cannot bind its engine tasks. {}", details.join(" "))
    }
}
