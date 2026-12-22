//! Why a brain refuses a graph or an operation.

use std::sync::Arc;

use acacia_core::AssetRef;

use crate::{BehaviorGraph, VmError};

/// Why a graph cannot bind to a brain: a leaf the graph calls is missing, or a
/// typed task node names an unregistered task type or carries configuration
/// its type refuses. Reported before the graph runs; the message names every
/// problem, in the graph's leaf order.
#[derive(Clone, Debug, thiserror::Error)]
#[error("{}", self.message())]
pub struct BehaviorContractError {
    brain_type: &'static str,
    asset: Arc<BehaviorGraph>,
    problems: Vec<BehaviorBindingProblem>,
}

impl BehaviorContractError {
    pub(super) fn new(
        brain_type: &'static str,
        asset: Arc<BehaviorGraph>,
        problems: Vec<BehaviorBindingProblem>,
    ) -> Self {
        Self {
            brain_type,
            asset,
            problems,
        }
    }

    /// The leaf provider type the graph was bound to.
    pub fn brain_type(&self) -> &str {
        self.brain_type
    }

    /// The graph that cannot bind.
    pub fn asset(&self) -> &BehaviorGraph {
        &self.asset
    }

    /// Every problem found, in the graph's leaf order.
    #[cfg(all(test, feature = "graph-authoring"))]
    pub(crate) fn problems(&self) -> &[BehaviorBindingProblem] {
        &self.problems
    }

    fn message(&self) -> String {
        let target = match self.asset.target_brain() {
            Some(authored) if !authored.is_empty() => format!(" (authored for '{authored}')"),
            _ => String::new(),
        };
        let details: Vec<&str> = self.problems.iter().map(|problem| problem.message.as_str()).collect();
        format!(
            "Behavior graph{target} cannot bind to brain '{}'. {}",
            self.brain_type,
            details.join(" ")
        )
    }
}

/// Why one leaf of a graph cannot bind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BehaviorBindingProblemKind {
    /// A condition, task or action the graph names is not bound by the brain.
    MissingLeaf,
    /// A typed task node names a task type the brain did not register.
    MissingTaskType,
    /// A required configuration field has no value.
    MissingRequiredValue,
    /// A configuration value does not have the field's kind, or names no member of its choice.
    IncompatibleValue,
    /// A configuration value names a field the task type does not declare.
    UnknownField,
    /// A configuration value references an asset that does not resolve to the field's type.
    UnresolvedAsset,
}

/// One reason a graph cannot bind, reported before the graph runs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BehaviorBindingProblem {
    pub(crate) kind: BehaviorBindingProblemKind,
    /// The leaf the graph requires.
    pub(crate) leaf: String,
    /// The configuration field at fault, or `None` for the leaf itself.
    pub(crate) field: Option<String>,
    pub(crate) message: String,
}

impl BehaviorBindingProblem {
    pub(super) fn new(kind: BehaviorBindingProblemKind, leaf: &str, field: Option<&str>, message: String) -> Self {
        Self {
            kind,
            leaf: leaf.to_string(),
            field: field.map(str::to_string),
            message,
        }
    }
}

/// Why a task type cannot be declared or registered.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum BehaviorTaskTypeError {
    #[error("'{0}' is not a valid task type identifier")]
    InvalidId(String),
    #[error("task type '{task}' declares field '{field}' twice")]
    DuplicateField { task: String, field: String },
    #[error("task type '{0}' is already registered")]
    DuplicateTaskType(String),
}

/// Why a brain could not carry out an operation.
#[derive(Clone, Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AgentBrainError {
    #[error("the brain has no behavior graph assigned")]
    NoGraph,
    #[error("behavior graph asset {graph:?} could not be loaded: {reason}")]
    GraphUnavailable {
        graph: AssetRef<BehaviorGraph>,
        reason: String,
    },
    #[error("the brain cannot start an operation from one of its own callbacks")]
    Dispatching,
    #[error("leaf '{0}' is bound more than once")]
    DuplicateLeaf(String),
    #[error(transparent)]
    TaskType(#[from] BehaviorTaskTypeError),
    #[error(transparent)]
    Contract(#[from] BehaviorContractError),
    #[error(transparent)]
    Vm(#[from] VmError),
}
