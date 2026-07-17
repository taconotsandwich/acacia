use crate::{LayerStatus, LeafKind};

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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VmYield {
    Leaf(LeafRequest),
    Complete(LayerStatus),
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum VmError {
    #[error("the behavior VM is waiting for a leaf result")]
    WaitingForLeaf,
    #[error("the behavior VM is not waiting for a leaf result")]
    NotWaitingForLeaf,
    #[error("the submitted leaf result has the wrong kind")]
    WrongLeafResultKind,
}
