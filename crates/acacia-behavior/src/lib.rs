#![forbid(unsafe_code)]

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
mod typed_task;
mod vm;

/// The supported binary format of compiled behavior graphs.
pub const BEHAVIOR_GRAPH_VERSION: u16 = 0;

#[cfg(feature = "graph-authoring")]
pub use graph::authoring;

pub use ecs::{
    BehaviorInstance, BehaviorInstanceGuard, BehaviorInstanceHandle, BehaviorInstanceId, BehaviorOwner, BehaviorPlugin,
    BehaviorRuntimeSet, ReleasedOwner,
};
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

// What the code `#[behavior_leaves]` and `#[behavior_task_type]` generate names.
#[cfg(feature = "native-scripts")]
#[doc(hidden)]
pub mod __private {
    pub use crate::brain::{
        BehaviorTaskRegistry, BehaviorTaskType, BehaviorTaskValue, DeclaredBehaviorTask, LeafProvider, LeafTable,
        choice_field, read_choice,
    };
}

// The macros name this crate by its own name, in its unit tests too.
#[cfg(all(test, feature = "native-scripts"))]
extern crate self as acacia_behavior;
