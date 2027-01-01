//! Script-facing API re-exports.

pub use crate::AbortPolicy;
pub use crate::BehaviorClock;
pub use crate::BehaviorGraph;
pub use crate::BtNodeKind;
#[cfg(feature = "native-scripts")]
pub use crate::ExecutionId;
pub use crate::ExecutionPhase;
pub use crate::ExitCause;
pub use crate::LayerStatus;
pub use crate::ParallelPolicy;
pub use crate::PausePolicy;
pub use crate::RegionKind;
pub use crate::RootCompletion;
pub use crate::blackboard::{Blackboard, BlackboardKey};
#[cfg(feature = "native-scripts")]
pub use crate::brain::{
    AgentBrain, AgentBrainError, BehaviorContractError, BehaviorTask, BehaviorTaskContext, FeedbackEventArgs,
    FeedbackKind, FeedbackResult, GraphChangedEventArgs, StateChangedEventArgs, TaskExitEventArgs, TaskTarget,
};
#[cfg(feature = "native-scripts")]
pub use acacia_script_rs_derive::{behavior_leaves, behavior_task_type};
