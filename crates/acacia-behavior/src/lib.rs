#![forbid(unsafe_code)]

#[cfg(feature = "native-scripts")]
mod blackboard;
#[cfg(feature = "native-scripts")]
mod brain;
mod bt;
mod ecs;
mod fsm;
mod graph;
#[cfg(feature = "inspection")]
pub mod inspection;
mod model;
mod snapshot;
#[cfg(feature = "native-scripts")]
mod typed_task;
mod vm;

/// The supported binary format of compiled behavior graphs.
pub const BEHAVIOR_GRAPH_VERSION: u16 = 0;

#[cfg(feature = "graph-authoring")]
pub use graph::authoring;

pub use ecs::{BehaviorInstance, BehaviorInstanceId, BehaviorOwner, BehaviorPlugin, BehaviorRuntimeSet, ReleasedOwner};
pub use graph::{
    BehaviorGraph, BtNode, FsmRegion, FsmState, FsmTransition, GraphError, GraphSource, LeafId, LeafRequirement,
    Region, RegionBody, RegionId, StateId,
};
pub use model::{
    AbortPolicy, BehaviorClock, BtNodeKind, ExecutionPhase, ExitCause, LayerStatus, LeafKind, ParallelPolicy,
    PausePolicy, RegionKind, RootCompletion,
};
pub use snapshot::{ActiveDelayTimer, BehaviorSnapshot, BtNodeStatus, StateChange};
pub use vm::{
    BEHAVIOR_HISTORY_CAPACITY, BehaviorHistoryEntry, BehaviorHistoryEvent, BehaviorInspection, BehaviorOutcome,
    BehaviorVm, ExecutionId, FEEDBACK_CAPACITY, FeedbackRejected, InspectedCondition, InspectedNode, InspectedState,
    InspectedTask, LeafRequest, LeafResult, SourceRevision, TaskExit, VmError, VmFeedback, VmStateChange, VmYield,
};

pub mod engine;
pub mod script;
