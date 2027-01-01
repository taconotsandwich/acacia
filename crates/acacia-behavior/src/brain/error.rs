//! Why a brain refuses a graph or an operation.

use std::sync::Arc;

use acacia_core::AssetRef;

use crate::typed_task::BehaviorBindingProblem;
use crate::{BehaviorClock, BehaviorGraph, VmError};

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
    #[error("two task types of the brain share the identifier '{0}'")]
    DuplicateTaskType(String),
    #[error(transparent)]
    Contract(#[from] BehaviorContractError),
    #[error("the time a tick covers must be finite and not negative")]
    InvalidDeltaTime,
    #[error("the {clock:?} clock cannot tick every {tick_interval} steps")]
    InvalidTickInterval { clock: BehaviorClock, tick_interval: u32 },
    #[error("the {owner:?} clock owns the brain, so a tick is refused")]
    WrongClock { owner: BehaviorClock },
    #[error("the brain already advanced in this step")]
    AlreadyAdvanced,
    #[error("the brain's execution is not active")]
    NotActive,
    #[error("the graph has no region named '{0}'")]
    UnknownRegion(String),
    #[error("region '{0}' is not active")]
    InactiveRegion(String),
    #[error("region '{0}' is active more than once, so its name does not say which")]
    AmbiguousRegion(String),
    #[error("region '{0}' is not a state machine")]
    RegionNotFsm(String),
    #[error("region '{region}' has no state named '{state}'")]
    UnknownState { region: String, state: String },
    /// A fault in the behavior runtime, which no script causes.
    #[error("the behavior runtime failed: {0}")]
    Runtime(String),
}

impl AgentBrainError {
    pub(super) fn runtime(reason: &str) -> Self {
        Self::Runtime(reason.to_string())
    }

    /// What a refusal of the VM means to the script that owns the brain.
    pub(super) fn of_vm(error: VmError) -> Self {
        match error {
            VmError::Busy => Self::Dispatching,
            VmError::InvalidDeltaTime => Self::InvalidDeltaTime,
            VmError::InvalidTickRate {
                clock, tick_interval, ..
            } => Self::InvalidTickInterval { clock, tick_interval },
            VmError::WrongClock { owner, .. } => Self::WrongClock { owner },
            VmError::AlreadyStepped { .. } => Self::AlreadyAdvanced,
            VmError::NotActive => Self::NotActive,
            VmError::UnknownRegion(region) => Self::UnknownRegion(region),
            VmError::InactiveRegion(region) => Self::InactiveRegion(region),
            VmError::AmbiguousRegion(region) => Self::AmbiguousRegion(region),
            VmError::RegionNotFsm(region) => Self::RegionNotFsm(region),
            VmError::UnknownState { region, state } => Self::UnknownState { region, state },
            fault @ (VmError::NotACondition(_)
            | VmError::NotWaitingForLeaf
            | VmError::NotWaitingForEvent
            | VmError::WrongLeafResultKind
            | VmError::NoOperation
            | VmError::InvalidStopCause(_)
            | VmError::RuntimeInvariant(_)) => Self::Runtime(fault.to_string()),
        }
    }
}
