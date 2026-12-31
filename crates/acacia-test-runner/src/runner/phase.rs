use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

use acacia_test::{FailureKind, TestFailure};

/// What a case's worker is doing, and how long the runner waits for it.
pub(super) struct Phase {
    name: &'static str,
    limit: Duration,
    deadline: Instant,
}

impl Phase {
    pub(super) fn begin(name: &'static str, limit: Duration) -> Self {
        Self {
            name,
            limit,
            deadline: Instant::now() + limit,
        }
    }

    /// The next step of the same phase, under the limit that is already running.
    pub(super) fn continue_as(&mut self, name: &'static str) {
        self.name = name;
    }

    /// Wait for the worker's answer this much past the limit.
    pub(super) fn with_grace(mut self, grace: Duration) -> Self {
        self.deadline += grace;
        self
    }

    /// Leave out of the limit a time that the phase stood still for.
    pub(super) fn pause(&mut self, paused: Duration) {
        self.deadline += paused;
    }

    pub(super) fn deadline(&self) -> Instant {
        self.deadline
    }

    /// The failure of a worker that didn't answer in this phase.
    pub(super) fn failure(&self, error: impl std::fmt::Display, canceled: &AtomicBool) -> TestFailure {
        if canceled.load(Ordering::Acquire) {
            TestFailure::new(FailureKind::Canceled, error.to_string())
        } else if Instant::now() >= self.deadline {
            TestFailure::new(
                FailureKind::Timeout,
                format!("{} took longer than {:?}: {error}", self.name, self.limit),
            )
        } else {
            TestFailure::new(FailureKind::Infrastructure, format!("{} failed: {error}", self.name))
        }
    }
}

#[cfg(test)]
#[path = "../tests/phase.rs"]
mod tests;
