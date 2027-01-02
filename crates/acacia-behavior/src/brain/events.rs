//! What a brain reports to the handlers a script adds, and the outcome
//! vocabulary other systems post to it.

use std::sync::Arc;

use crate::{BehaviorGraph, ExecutionId, ExitCause, FeedbackRejected, LayerStatus};

/// What a posted outcome reports. The runtime gives a kind no meaning: the
/// sender and the handler agree on it, so declare each kind once, as a
/// `const` both of them read.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct FeedbackKind(u32);

impl FeedbackKind {
    /// The kind `value` stands for.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The number that stands for the kind.
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Whether an execution accepted a posted outcome.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum FeedbackResult {
    /// The outcome will be delivered at the start of a later evaluation.
    Queued,
    /// The activation has ended or never belonged to this execution.
    StaleExecution,
    /// The bounded queue is full, so the outcome was not kept.
    QueueFull,
}

impl FeedbackResult {
    /// What the VM's answer to a posted outcome means to the poster.
    pub(super) fn of(posted: Result<(), FeedbackRejected>) -> Self {
        match posted {
            Ok(()) => Self::Queued,
            Err(FeedbackRejected::Stale) => Self::StaleExecution,
            Err(FeedbackRejected::Full) => Self::QueueFull,
        }
    }
}

/// A finite-state region of a brain's graph entered a state.
#[derive(Clone, Debug, PartialEq)]
pub struct StateChangedEventArgs {
    pub(super) region: String,
    pub(super) from_state: Option<String>,
    pub(super) to_state: String,
    pub(super) transition_priority: i32,
    pub(super) was_forced: bool,
    pub(super) execution: ExecutionId,
}

impl StateChangedEventArgs {
    /// The name of the region that changed state.
    pub fn region(&self) -> &str {
        &self.region
    }

    /// The state the region left, or `None` when it entered its initial state.
    pub fn from_state(&self) -> Option<&str> {
        self.from_state.as_deref()
    }

    /// The state the region entered.
    pub fn to_state(&self) -> &str {
        &self.to_state
    }

    /// The priority of the transition that fired.
    pub fn transition_priority(&self) -> i32 {
        self.transition_priority
    }

    /// Whether a forced state change, not a transition, entered the state.
    pub fn was_forced(&self) -> bool {
        self.was_forced
    }

    /// The activation of the entered state; re-entering a state yields a new one.
    pub fn execution(&self) -> ExecutionId {
        self.execution
    }
}

/// A brain replaced its graph.
#[derive(Clone, Debug)]
pub struct GraphChangedEventArgs {
    pub(super) previous_asset: Option<Arc<BehaviorGraph>>,
    pub(super) new_asset: Arc<BehaviorGraph>,
}

impl GraphChangedEventArgs {
    /// The graph that drove the brain before, or `None` when it had none.
    pub fn previous_asset(&self) -> Option<&BehaviorGraph> {
        self.previous_asset.as_deref()
    }

    /// The graph that drives the brain now.
    pub fn new_asset(&self) -> &BehaviorGraph {
        &self.new_asset
    }
}

/// A task activation ended. Every task that started ends exactly once.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskExitEventArgs {
    pub(super) task: String,
    pub(super) execution: ExecutionId,
    pub(super) status: LayerStatus,
    pub(super) cause: ExitCause,
    pub(super) graph_revision: u64,
}

impl TaskExitEventArgs {
    /// The name of the task leaf.
    pub fn task(&self) -> &str {
        &self.task
    }

    /// The activation that ended.
    pub fn execution(&self) -> ExecutionId {
        self.execution
    }

    /// The status the task reported, or [`LayerStatus::Running`] when it was ended first.
    pub fn status(&self) -> LayerStatus {
        self.status
    }

    /// Why the activation ended.
    pub fn cause(&self) -> ExitCause {
        self.cause
    }

    /// The revision of the graph the task belonged to.
    pub fn graph_revision(&self) -> u64 {
        self.graph_revision
    }
}

/// An outcome posted for one activation, delivered at the start of an
/// evaluation in the order it was posted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeedbackEventArgs {
    pub(super) execution: ExecutionId,
    pub(super) kind: FeedbackKind,
    pub(super) value: u64,
}

impl FeedbackEventArgs {
    /// The activation the outcome was posted for.
    pub fn execution(&self) -> ExecutionId {
        self.execution
    }

    /// What the outcome reports, as the sender and the handler agree.
    pub fn kind(&self) -> FeedbackKind {
        self.kind
    }

    /// The sender's outcome value.
    pub fn value(&self) -> u64 {
        self.value
    }
}
