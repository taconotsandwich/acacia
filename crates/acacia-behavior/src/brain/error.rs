//! Why a brain refuses a graph or an operation.

use std::sync::Arc;

use acacia_core::AssetRef;

use crate::typed_task::{BehaviorBindingProblem, BehaviorTaskTypeError};
use crate::{BehaviorGraph, VmError};

/// Why a graph cannot bind to a brain: a leaf the graph calls is missing, or a
/// typed task node names an unregistered task type, carries configuration its
/// type refuses, or names an engine task that writes a component the script
/// does not declare. Reported before the graph runs. The message names every
/// problem, those of the brain's own leaves before those of engine tasks,
/// each in the graph's leaf order.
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

    /// Every problem found, in the order the message names them.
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
    #[error("the default target always means the behavior's owner")]
    InvalidTarget,
    #[error("leaf '{0}' is bound more than once")]
    DuplicateLeaf(String),
    #[error(transparent)]
    TaskType(#[from] BehaviorTaskTypeError),
    #[error(transparent)]
    Contract(#[from] BehaviorContractError),
    #[error(transparent)]
    Vm(#[from] VmError),
}
