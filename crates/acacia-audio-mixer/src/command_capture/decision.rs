use super::graph_replay::ReplayFailure;
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

/// A monotone external signal observed by the renderer. The call index matters:
/// readiness may change between two decisions at the same DSP sample.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RecordedDecision {
    pub queries: u64,
    pub first_true: Option<u64>,
    pub reversed: bool,
}

impl RecordedDecision {
    test_access! {
        pub(crate) fn validate(self) -> Result<(), acacia_audio_core::AudioError> {
            if self.reversed || self.first_true.is_some_and(|index| index >= self.queries) {
                return Err(super::replay::invalid(
                    "invalid or non-monotone recorded decision",
                ));
            }
            Ok(())
        }
    }
}

#[derive(Debug)]
struct Replay {
    decision: RecordedDecision,
    failed: Arc<ReplayFailure>,
}
test_access! {

#[derive(Debug)]
pub(crate) struct DecisionTrace {
    enabled: AtomicBool,
    queries: AtomicU64,
    first_true: AtomicU64,
    reversed: AtomicBool,
    replay: Option<Replay>,
}
}

impl Default for DecisionTrace {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            queries: AtomicU64::new(0),
            first_true: AtomicU64::new(u64::MAX),
            reversed: AtomicBool::new(false),
            replay: None,
        }
    }
}

impl DecisionTrace {
    test_access! {
        pub(crate) fn enable(&self) {
            self.enabled.store(true, Ordering::Release);
        }
    }

    pub(crate) fn capture_cursor(&self) -> u64 {
        self.enable();
        self.queries.load(Ordering::Acquire)
    }

    pub(crate) fn recorded_since(&self, cursor: u64) -> RecordedDecision {
        let mut recorded = self.recorded();
        recorded.reversed |= cursor > recorded.queries;
        recorded.queries = recorded.queries.saturating_sub(cursor);
        recorded.first_true = recorded
            .first_true
            .filter(|_| recorded.queries > 0)
            .map(|first| first.saturating_sub(cursor));
        recorded
    }

    pub(crate) fn replay(
        decision: RecordedDecision,
        failed: Arc<ReplayFailure>,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        decision.validate()?;
        Ok(Self {
            replay: Some(Replay { decision, failed }),
            ..Default::default()
        })
    }
    test_access! {

        pub(crate) fn query(&self, read: impl FnOnce() -> bool) -> bool {
            if let Some(replay) = &self.replay {
                let index = self.queries.fetch_add(1, Ordering::Relaxed);
                if index >= replay.decision.queries {
                    replay.failed.value.store(true, Ordering::Relaxed);
                    return false;
                }
                return replay
                    .decision
                    .first_true
                    .is_some_and(|first| index >= first);
            }
            let value = read();
            if self.enabled.load(Ordering::Acquire) {
                let index = self.queries.fetch_add(1, Ordering::Relaxed);
                if value {
                    self.first_true.fetch_min(index, Ordering::Release);
                } else if self.first_true.load(Ordering::Acquire) < index {
                    self.reversed.store(true, Ordering::Release);
                }
            }
            value
        }
    }

    test_access! {

        pub(crate) fn recorded(&self) -> RecordedDecision {
            let queries = self.queries.load(Ordering::Acquire);
            let first = self.first_true.load(Ordering::Acquire);
            RecordedDecision {
                queries,
                first_true: (first != u64::MAX).then_some(first),
                reversed: self.reversed.load(Ordering::Acquire),
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/command_capture/decision_memory.rs"]
mod memory_tests;
