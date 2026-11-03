use crate::{BtNodeKind, LayerStatus, LeafId, RegionId};

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct BtRuntimeNodeId(u32);

impl BtRuntimeNodeId {
    pub(super) fn from_index(index: usize) -> Self {
        Self(u32::try_from(index).expect("behavior-tree node index exceeds u32"))
    }

    pub(crate) const fn index(self) -> usize {
        self.0 as usize
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BtCompletion {
    Tick(LayerStatus),
    Abort,
    Reset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BtRequest {
    Condition {
        leaf: LeafId,
        just_entered: bool,
    },
    Task {
        node: BtRuntimeNodeId,
        leaf: LeafId,
        just_entered: bool,
    },
    RunCreate {
        node: BtRuntimeNodeId,
        region: RegionId,
    },
    RunTick {
        node: BtRuntimeNodeId,
        delta_time: f32,
    },
    RunAbort {
        node: BtRuntimeNodeId,
    },
    LeafAbort {
        node: BtRuntimeNodeId,
        leaf: LeafId,
    },
    Complete(BtCompletion),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BtResponse {
    Condition(bool),
    Task(LayerStatus),
    RunCreated,
    RunStatus(LayerStatus),
    RunAborted,
    LeafAbortDelivered,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BtNodeSnapshot {
    pub(crate) path: String,
    pub(crate) kind: BtNodeKind,
    pub(crate) status: LayerStatus,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub(crate) enum BtRuntimeError {
    #[error("the behavior-tree runtime is already executing an operation")]
    Busy,
    #[error("the behavior-tree runtime is not waiting for a response")]
    NotWaiting,
    #[error("the behavior-tree response does not match the pending request")]
    UnexpectedResponse,
    #[error("behavior-tree delta time must be finite and non-negative")]
    InvalidDeltaTime,
    #[error("the behavior-tree runtime has no operation to cancel")]
    NoOperation,
}
