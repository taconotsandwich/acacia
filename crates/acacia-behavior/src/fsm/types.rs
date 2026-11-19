use crate::{LayerStatus, LeafId, RegionId, StateId};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct FsmStateChange {
    pub(crate) region: RegionId,
    pub(crate) from: Option<StateId>,
    pub(crate) to: StateId,
    pub(crate) priority: i32,
    pub(crate) forced: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FsmCompletion {
    Tick(LayerStatus),
    ForceState,
    Abort,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum FsmRequest {
    Condition(LeafId),
    Action(LeafId),
    ExitAction(LeafId),
    StateEntered,
    CreateBody(RegionId),
    TickBody { region: RegionId, delta_time: f32 },
    AbortBody(RegionId),
    DeliverStateChange(FsmStateChange),
    Complete(FsmCompletion),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FsmResponse {
    Condition(bool),
    ActionComplete,
    StateEntered,
    BodyCreated,
    BodyTicked(LayerStatus),
    BodyAborted,
    StateChangeDelivered,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FsmTimerSnapshot {
    pub(crate) region: RegionId,
    pub(crate) declaration_index: usize,
    pub(crate) from: Option<StateId>,
    pub(crate) to: StateId,
    pub(crate) elapsed: f32,
    pub(crate) delay: f32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum FsmError {
    #[error("the FSM runtime is already executing an operation")]
    Busy,
    #[error("the FSM runtime is not waiting for a response")]
    NotWaiting,
    #[error("invalid FSM tick delta time")]
    InvalidDeltaTime,
    #[error("the FSM runtime has no operation to cancel")]
    NoOperation,
    #[error("state index {0} does not belong to this FSM region")]
    UnknownState(usize),
    #[error("the FSM response does not match the pending request")]
    UnexpectedResponse,
}
