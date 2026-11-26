use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RecordedDecision {
    pub queries: u64,
    pub first_true: Option<u64>,
    pub reversed: bool,
}

impl RecordedDecision {
    pub fn validate(self) -> Result<(), AudioError> {
        if self.reversed || self.first_true.is_some_and(|index| index >= self.queries) {
            return Err(AudioError::InvalidParameter {
                name: "command replay",
                reason: "invalid or non-monotone recorded decision",
            });
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct ReplayFailure {
    value: AtomicBool,
    _storage: MemoryReservation,
}

impl ReplayFailure {
    pub fn new(memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let storage =
            memory.reserve(AudioMemoryCategory::Dsp, arc_storage_bytes::<Self>() as u64)?;
        Ok(Arc::new(Self {
            value: AtomicBool::new(false),
            _storage: storage,
        }))
    }

    pub fn failed(&self) -> bool {
        self.value.load(Ordering::Relaxed)
    }

    pub fn mark_failed(&self) {
        self.value.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug)]
struct Replay {
    decision: RecordedDecision,
    failed: Arc<ReplayFailure>,
}

#[derive(Debug)]
pub struct DecisionTrace {
    enabled: AtomicBool,
    queries: AtomicU64,
    first_true: AtomicU64,
    reversed: AtomicBool,
    replay: Option<Replay>,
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
    pub fn enable(&self) {
        self.enabled.store(true, Ordering::Release);
    }

    pub fn capture_cursor(&self) -> u64 {
        self.enable();
        self.queries.load(Ordering::Acquire)
    }

    pub fn recorded_since(&self, cursor: u64) -> RecordedDecision {
        let mut recorded = self.recorded();
        recorded.reversed |= cursor > recorded.queries;
        recorded.queries = recorded.queries.saturating_sub(cursor);
        recorded.first_true = recorded
            .first_true
            .filter(|_| recorded.queries > 0)
            .map(|first| first.saturating_sub(cursor));
        recorded
    }

    pub fn replay(
        decision: RecordedDecision,
        failed: Arc<ReplayFailure>,
    ) -> Result<Self, AudioError> {
        decision.validate()?;
        Ok(Self {
            replay: Some(Replay { decision, failed }),
            ..Default::default()
        })
    }

    pub fn query(&self, read: impl FnOnce() -> bool) -> bool {
        if let Some(replay) = &self.replay {
            let index = self.queries.fetch_add(1, Ordering::Relaxed);
            if index >= replay.decision.queries {
                replay.failed.mark_failed();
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

    pub fn recorded(&self) -> RecordedDecision {
        let queries = self.queries.load(Ordering::Acquire);
        let first = self.first_true.load(Ordering::Acquire);
        RecordedDecision {
            queries,
            first_true: (first != u64::MAX).then_some(first),
            reversed: self.reversed.load(Ordering::Acquire),
        }
    }
}

#[cfg(test)]
#[path = "tests/decision_memory.rs"]
mod memory_tests;
