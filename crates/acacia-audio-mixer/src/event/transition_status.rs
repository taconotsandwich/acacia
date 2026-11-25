use super::TransitionLatePolicy;

use acacia_audio_voice::voice::group::GroupStart;

use acacia_audio_core::AudioError;
use acacia_audio_core::memory::AudioMemoryInternal;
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
pub struct TransitionProgress {
    #[cfg(feature = "test-support")]
    pub cancellation: acacia_audio_capture_api::DecisionTrace,
    #[cfg(not(feature = "test-support"))]
    pub(crate) cancellation: acacia_audio_capture_api::DecisionTrace,
    #[cfg(feature = "test-support")]
    pub fade_commit: acacia_audio_capture_api::DecisionTrace,
    #[cfg(not(feature = "test-support"))]
    pub(crate) fade_commit: acacia_audio_capture_api::DecisionTrace,
    replaying: bool,
    _storage: acacia_audio_core::memory::MemoryReservation,
    pub start: Arc<GroupStart>,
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

    pub fn new(
        start: Arc<GroupStart>,
        sample: u64,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, AudioError> {
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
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

    pub fn try_cancel(&self) -> bool {
        if !matches!(
            self.start.state(),
            acacia_audio_voice::voice::group::GroupStartState::Waiting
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
    test_access! {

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
    }

    pub fn fade_sample(&self) -> Option<u64> {
        (self.phase.load(Ordering::Acquire) == TransitionPhase::Fading as u8)
            .then(|| self.departure.load(Ordering::Relaxed))
    }
    test_access! {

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
    }

    test_access! {

        pub(crate) fn replay(
            start: Arc<GroupStart>,
            sample: u64,
            cancellation: acacia_audio_capture_api::RecordedDecision,
            fade: acacia_audio_capture_api::RecordedDecision,
            failed: Arc<acacia_audio_capture_api::ReplayFailure>,
            memory: &acacia_audio_core::AudioMemory,
        ) -> Result<Self, AudioError> {
            Ok(Self {
                cancellation: acacia_audio_capture_api::DecisionTrace::replay(
                    cancellation,
                    Arc::clone(&failed),
                )?,
                fade_commit: acacia_audio_capture_api::DecisionTrace::replay(fade, failed)?,
                replaying: true,
                ..Self::new(start, sample, memory)?
            })
        }
    }

    pub(crate) fn update_destination(&self, sample: u64) {
        self.sample.store(sample, Ordering::Relaxed);
    }

    pub fn read(&self) -> (TransitionPhase, u64) {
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
            acacia_audio_voice::voice::group::GroupStartState::Started(sample) => {
                (TransitionPhase::Started, sample)
            }
            acacia_audio_voice::voice::group::GroupStartState::Cancelled => {
                (TransitionPhase::Cancelled, sample)
            }
            acacia_audio_voice::voice::group::GroupStartState::Rejected => {
                (TransitionPhase::Rejected, sample)
            }
            acacia_audio_voice::voice::group::GroupStartState::Waiting => (phase, sample),
        }
    }
}

#[derive(Clone)]
pub struct TransitionObservation {
    pub status: TransitionStatus,
    pub progress: Option<Arc<TransitionProgress>>,
}

impl TransitionObservation {
    pub fn read(&self) -> TransitionStatus {
        let mut status = self.status;
        if let Some(progress) = &self.progress {
            let (phase, sample) = progress.read();
            status.phase = phase;
            status.start_sample = Some(sample);
        }
        status
    }
}
