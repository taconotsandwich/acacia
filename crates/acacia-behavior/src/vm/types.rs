use crate::{ExitCause, LayerStatus, LeafKind, RegionId, StateId};

/// One activation of a task or FSM state. A VM never reuses an identity, so re-entering a node,
/// restarting and replacing the graph all produce new ones.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ExecutionId(u64);

impl ExecutionId {
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    pub const fn to_bits(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LeafRequest {
    pub index: u32,
    pub kind: LeafKind,
    pub just_entered: bool,
    pub execution: Option<ExecutionId>,
    pub exit_action: bool,
}

/// `status` is the result the task reported, or `Running` when it was ended before reporting one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TaskExit {
    pub index: u32,
    pub execution: ExecutionId,
    pub status: LayerStatus,
    pub cause: ExitCause,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LeafResult {
    Condition(bool),
    Task(LayerStatus),
    Action,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VmStateChange {
    pub region: RegionId,
    pub from: Option<StateId>,
    pub to: StateId,
    pub priority: i32,
    pub forced: bool,
    pub execution: ExecutionId,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VmYield {
    Leaf(LeafRequest),
    StateChanged(VmStateChange),
    TaskExited(TaskExit),
    Complete(LayerStatus),
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum VmError {
    #[error("the behavior VM is already executing an operation")]
    Busy,
    #[error("behavior delta time must be finite and non-negative")]
    InvalidDeltaTime,
    #[error("the behavior VM is not waiting for a leaf result")]
    NotWaitingForLeaf,
    #[error("the behavior VM is not waiting for an event continuation")]
    NotWaitingForEvent,
    #[error("the submitted leaf result has the wrong kind")]
    WrongLeafResultKind,
    #[error("the behavior VM has no operation to cancel")]
    NoOperation,
    #[error("the behavior execution is not active")]
    NotActive,
    #[error("a behavior execution cannot be stopped with exit cause {0:?}")]
    InvalidStopCause(ExitCause),
    #[error("behavior graph has no region named '{0}'")]
    UnknownRegion(String),
    #[error("behavior region '{0}' is not active")]
    InactiveRegion(String),
    #[error("behavior region '{0}' is active more than once, so it cannot be named alone")]
    AmbiguousRegion(String),
    #[error("behavior region '{0}' is not an FSM")]
    RegionNotFsm(String),
    #[error("FSM region '{region}' has no state named '{state}'")]
    UnknownState { region: String, state: String },
    #[error("behavior runtime invariant failed: {0}")]
    RuntimeInvariant(&'static str),
}
