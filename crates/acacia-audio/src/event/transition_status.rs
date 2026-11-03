use super::{AudioEventId, AudioEvents, TransitionLatePolicy};
use crate::{AudioError, voice::group::GroupStart};
use std::sync::{
    Arc,
    atomic::{AtomicU8, AtomicU64, Ordering},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum TransitionPhase {
    Preparing = 0,
    WaitingForData = 1,
    Scheduled = 2,
    Fading = 3,
    Started = 4,
    Cancelled = 5,
    Rejected = 6,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransitionStatus {
    /// A cancellation attempt is waiting for an event update or voice capacity.
    pub cancellation_requested: bool,
    pub phase: TransitionPhase,
    pub late_policy: TransitionLatePolicy,
    pub destination_seconds: f64,
    /// Planned destination start until Started, then its actual rendered sample.
    /// None while the request has not yet selected a boundary.
    pub start_sample: Option<u64>,
}

#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct RecordedTransitionProgress {
    pub phase: u8,
    pub sample: u64,
    pub departure: Option<u64>,
}

/// Only the renderer publishes progress after the prepared command is queued.
/// This observation owns no musical deadline and cannot retain scheduling quota.
#[derive(Debug)]
pub(crate) struct TransitionProgress {
    pub(crate) cancellation: crate::command_capture::decision::DecisionTrace,
    pub(crate) fade_commit: crate::command_capture::decision::DecisionTrace,
    replaying: bool,
    _storage: crate::memory::MemoryReservation,
    pub(crate) start: Arc<GroupStart>,
    phase: AtomicU8,
    sample: AtomicU64,
    departure: AtomicU64,
}

impl TransitionProgress {
    pub(crate) fn checkpoint(&self) -> RecordedTransitionProgress {
        let departure = self.departure.load(Ordering::Acquire);
        RecordedTransitionProgress {
            phase: self.phase.load(Ordering::Acquire),
            sample: self.sample.load(Ordering::Acquire),
            departure: (departure != u64::MAX).then_some(departure),
        }
    }

    pub(crate) fn restore_checkpoint(
        &self,
        state: RecordedTransitionProgress,
    ) -> Result<(), AudioError> {
        if state.phase > TransitionPhase::Rejected as u8
            || state.phase == TransitionPhase::Started as u8
            || (state.phase == TransitionPhase::Fading as u8 && state.departure.is_none())
            || state.departure == Some(u64::MAX)
        {
            return Err(AudioError::InvalidParameter {
                name: "recorded transition progress",
                reason: "invalid phase or fade departure",
            });
        }
        self.phase.store(state.phase, Ordering::Relaxed);
        self.sample.store(state.sample, Ordering::Relaxed);
        self.departure
            .store(state.departure.unwrap_or(u64::MAX), Ordering::Relaxed);
        Ok(())
    }

    pub(crate) fn new(
        start: Arc<GroupStart>,
        sample: u64,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        let storage = memory.reserve(
            crate::AudioMemoryCategory::Dsp,
            crate::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(Self {
            cancellation: Default::default(),
            fade_commit: Default::default(),
            replaying: false,
            _storage: storage,
            start,
            phase: AtomicU8::new(TransitionPhase::Preparing as u8),
            sample: AtomicU64::new(sample),
            departure: AtomicU64::new(u64::MAX),
        })
    }

    pub(crate) fn publish(&self, phase: TransitionPhase, sample: u64) -> bool {
        let mut previous = self.phase.load(Ordering::Acquire);
        loop {
            if previous >= TransitionPhase::Fading as u8 {
                return false;
            }
            self.sample.store(sample, Ordering::Relaxed);
            match self.phase.compare_exchange_weak(
                previous,
                phase as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(current) => previous = current,
            }
        }
    }

    pub(crate) fn try_cancel(&self) -> bool {
        if !matches!(
            self.start.state(),
            crate::voice::group::GroupStartState::Waiting
        ) {
            return false;
        }
        let mut previous = self.phase.load(Ordering::Acquire);
        loop {
            if previous >= TransitionPhase::Fading as u8 {
                return false;
            }
            match self.phase.compare_exchange_weak(
                previous,
                TransitionPhase::Cancelled as u8,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(current) => previous = current,
            }
        }
    }

    pub(crate) fn cancellation_won(&self) -> bool {
        let cancelled = self
            .cancellation
            .query(|| self.phase.load(Ordering::Acquire) == TransitionPhase::Cancelled as u8);
        if cancelled && self.replaying {
            self.phase
                .store(TransitionPhase::Cancelled as u8, Ordering::Release);
        }
        cancelled
    }

    pub(super) fn fade_sample(&self) -> Option<u64> {
        (self.phase.load(Ordering::Acquire) == TransitionPhase::Fading as u8)
            .then(|| self.departure.load(Ordering::Relaxed))
    }

    pub(crate) fn commit_fade(&self, departure: u64, destination: u64) -> bool {
        self.departure.store(departure, Ordering::Relaxed);
        let committed = self
            .fade_commit
            .query(|| self.publish(TransitionPhase::Fading, destination));
        if self.replaying {
            if committed {
                self.publish(TransitionPhase::Fading, destination);
            } else {
                self.phase
                    .store(TransitionPhase::Cancelled as u8, Ordering::Release);
            }
        }
        committed
    }

    pub(crate) fn replay(
        start: Arc<GroupStart>,
        sample: u64,
        cancellation: crate::command_capture::RecordedDecision,
        fade: crate::command_capture::RecordedDecision,
        failed: Arc<crate::command_capture::graph_replay::ReplayFailure>,
        memory: &crate::AudioMemory,
    ) -> Result<Self, AudioError> {
        Ok(Self {
            cancellation: crate::command_capture::decision::DecisionTrace::replay(
                cancellation,
                Arc::clone(&failed),
            )?,
            fade_commit: crate::command_capture::decision::DecisionTrace::replay(fade, failed)?,
            replaying: true,
            ..Self::new(start, sample, memory)?
        })
    }

    pub(crate) fn update_destination(&self, sample: u64) {
        self.sample.store(sample, Ordering::Relaxed);
    }

    pub(crate) fn read(&self) -> (TransitionPhase, u64) {
        let phase = match self.phase.load(Ordering::Acquire) {
            1 => TransitionPhase::WaitingForData,
            2 => TransitionPhase::Scheduled,
            3 => TransitionPhase::Fading,
            5 => TransitionPhase::Cancelled,
            6 => TransitionPhase::Rejected,
            _ => TransitionPhase::Preparing,
        };
        let sample = self.sample.load(Ordering::Relaxed);
        match self.start.state() {
            crate::voice::group::GroupStartState::Started(sample) => {
                (TransitionPhase::Started, sample)
            }
            crate::voice::group::GroupStartState::Cancelled => (TransitionPhase::Cancelled, sample),
            crate::voice::group::GroupStartState::Rejected => (TransitionPhase::Rejected, sample),
            crate::voice::group::GroupStartState::Waiting => (phase, sample),
        }
    }
}

#[derive(Clone)]
pub(super) struct TransitionObservation {
    pub status: TransitionStatus,
    pub progress: Option<Arc<TransitionProgress>>,
}

impl TransitionObservation {
    fn read(&self) -> TransitionStatus {
        let mut status = self.status;
        if let Some(progress) = &self.progress {
            let (phase, sample) = progress.read();
            status.phase = phase;
            status.start_sample = Some(sample);
        }
        status
    }
}

impl AudioEvents {
    /// Latest accepted transition or live seek, retained until restart or a new
    /// request. Renderer progress may lead the audible output clock. Nested
    /// parents expose their child's status, including its final outcome.
    pub fn transition_status(
        &self,
        id: AudioEventId,
    ) -> Result<Option<TransitionStatus>, AudioError> {
        let instance = self
            .instance(id)
            .filter(|instance| !instance.released)
            .ok_or_else(|| AudioError::InvalidEvent("unknown or released event".into()))?;
        if let Some(child) = instance.nested.children.current {
            return self.transition_status(child);
        }
        let mut status = instance
            .last_transition
            .as_ref()
            .map(TransitionObservation::read);
        if let (Some(status), Some(request)) = (&mut status, &instance.transition) {
            status.cancellation_requested = request.cancel_requested;
            if request.start.is_none() {
                status.start_sample =
                    request.planned_destination(self.concurrency.lock().clock.sample_rate());
            }
        }
        Ok(status)
    }
}
