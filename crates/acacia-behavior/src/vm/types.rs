use crate::{LayerStatus, LeafKind, RegionId, StateId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LeafRequest {
    pub index: u32,
    pub kind: LeafKind,
    pub just_entered: bool,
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
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VmYield {
    Leaf(LeafRequest),
    StateChanged(VmStateChange),
    LeafAborted(u32),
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
    #[error("behavior graph has no region named '{0}'")]
    UnknownRegion(String),
    #[error("behavior region '{0}' is not active")]
    InactiveRegion(String),
    #[error("behavior region '{0}' is not an FSM")]
    RegionNotFsm(String),
    #[error("FSM region '{region}' has no state named '{state}'")]
    UnknownState { region: String, state: String },
    #[error("behavior runtime invariant failed: {0}")]
    RuntimeInvariant(&'static str),
}
