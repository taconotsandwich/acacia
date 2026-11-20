use crate::voice::monitor::VoiceMonitorInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

const WAITING: u64 = u64::MAX;
const CANCELLED: u64 = u64::MAX - 1;
const REJECTED: u64 = u64::MAX - 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RecordedGroupGate {
    Waiting,
    Started { dsp_sample: u64, render_frame: u64 },
    Cancelled { render_frame: Option<u64> },
    Rejected { render_frame: Option<u64> },
}

pub enum GroupStartState {
    Waiting,
    Started(u64),
    Cancelled,
    Rejected,
}

/// A group keeps every source at its initial frame until all producers are
/// primed. Only the render thread opens it, before rendering any group member.
#[derive(Debug)]
pub struct GroupStart {
    pub(crate) id: u64,
    pub(crate) readiness: crate::command_capture::decision::DecisionTrace,
    producers:
        [Option<crate::voice::stream::manual::PrimingSignal>; crate::command::MAX_GROUP_VOICES + 1],
    _storage: acacia_audio_core::memory::MemoryReservation,
    presets: [Option<crate::VoiceMonitor>; crate::command::MAX_GROUP_VOICES + 1],
    sample: AtomicU64,
    started_frame: AtomicU64,
    terminal_frame: AtomicU64,
    replay: Option<RecordedGroupGate>,
}

impl GroupStart {
    pub fn new(
        producers: impl IntoIterator<Item = crate::voice::stream::manual::PrimingSignal>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            readiness: Default::default(),
            producers: std::array::from_fn(|_| None),
            presets: std::array::from_fn(|_| None),
            sample: AtomicU64::new(WAITING),
            started_frame: AtomicU64::new(u64::MAX),
            terminal_frame: AtomicU64::new(u64::MAX),
            replay: None,
            _storage: storage,
        }
        .with_producers(producers))
    }

    pub fn with_producers(
        mut self,
        producers: impl IntoIterator<Item = crate::voice::stream::manual::PrimingSignal>,
    ) -> Self {
        let mut producers = producers.into_iter();
        self.producers = std::array::from_fn(|_| producers.next());
        assert!(
            producers.next().is_none(),
            "bounded group producer prerequisites"
        );
        self
    }

    pub(crate) fn validate_gate(
        gate: RecordedGroupGate,
    ) -> Result<(), acacia_audio_core::AudioError> {
        if matches!(gate, RecordedGroupGate::Started { dsp_sample, .. } if dsp_sample >= REJECTED) {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "recorded group",
                reason: "invalid start sample",
            });
        }
        Ok(())
    }

    pub fn with_presets(mut self, mut monitors: impl Iterator<Item = crate::VoiceMonitor>) -> Self {
        self.presets = std::array::from_fn(|_| monitors.next());
        assert!(
            monitors.next().is_none(),
            "bounded group preset prerequisites"
        );
        self
    }

    pub(crate) fn prepare(&self, sample: u64, render_frame: u64) {
        if self.replay.is_none() && self.sample.load(Ordering::Acquire) == WAITING && self.primed()
        {
            self.started_frame.store(render_frame, Ordering::Relaxed);
            let _ = self.sample.compare_exchange(
                WAITING,
                sample.min(REJECTED - 1),
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        }
    }

    pub(crate) fn replay(
        gate: RecordedGroupGate,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Self::validate_gate(gate)?;
        Ok(Self {
            replay: Some(gate),
            ..Self::new(std::iter::empty(), memory)?
        })
    }

    pub(crate) fn before_frame(&self, frame: u64) {
        if let Some(gate) = self.replay {
            let ready = match gate {
                RecordedGroupGate::Started {
                    dsp_sample,
                    render_frame,
                } if frame >= render_frame => Some(dsp_sample),
                RecordedGroupGate::Cancelled {
                    render_frame: Some(at),
                } if frame >= at => Some(CANCELLED),
                RecordedGroupGate::Rejected {
                    render_frame: Some(at),
                } if frame >= at => Some(REJECTED),
                _ => None,
            };
            if let Some(sample) = ready.filter(|_| self.sample.load(Ordering::Acquire) == WAITING) {
                self.started_frame.store(frame, Ordering::Relaxed);
                let _ = self.sample.compare_exchange(
                    WAITING,
                    sample,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
        }
        if self.cancelled() {
            let _ = self.terminal_frame.compare_exchange(
                u64::MAX,
                frame,
                Ordering::Release,
                Ordering::Relaxed,
            );
        }
    }

    pub(crate) fn recorded(&self) -> RecordedGroupGate {
        match self.state() {
            GroupStartState::Waiting => RecordedGroupGate::Waiting,
            GroupStartState::Started(dsp_sample) => RecordedGroupGate::Started {
                dsp_sample,
                render_frame: self.started_frame.load(Ordering::Acquire),
            },
            state => {
                let frame = self.terminal_frame.load(Ordering::Acquire);
                let render_frame = (frame != u64::MAX).then_some(frame);
                match state {
                    GroupStartState::Cancelled => RecordedGroupGate::Cancelled { render_frame },
                    _ => RecordedGroupGate::Rejected { render_frame },
                }
            }
        }
    }
    test_access! {

        pub(crate) fn primed(&self) -> bool {
            self.readiness.query(|| {
                self.producers
                    .iter()
                    .flatten()
                    .all(crate::voice::stream::manual::PrimingSignal::ready)
                    && self
                        .presets
                        .iter()
                        .flatten()
                        .all(crate::VoiceMonitor::preset_ready)
            })
        }
    }

    pub(crate) fn replay_readiness(
        decision: crate::command_capture::RecordedDecision,
        failed: Arc<crate::command_capture::graph_replay::ReplayFailure>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        Ok(Self {
            readiness: crate::command_capture::decision::DecisionTrace::replay(decision, failed)?,
            ..Self::new(std::iter::empty(), memory)?
        })
    }
    test_access! {

        pub(crate) fn cancel(&self) {
            let _ =
                self.sample
                    .compare_exchange(WAITING, CANCELLED, Ordering::AcqRel, Ordering::Acquire);
        }
    }

    test_access! {

        pub(crate) fn reject(&self) {
            let _ =
                self.sample
                    .compare_exchange(WAITING, REJECTED, Ordering::AcqRel, Ordering::Acquire);
        }
    }

    pub fn state(&self) -> GroupStartState {
        match self.sample.load(Ordering::Acquire) {
            WAITING => GroupStartState::Waiting,
            CANCELLED => GroupStartState::Cancelled,
            REJECTED => GroupStartState::Rejected,
            sample => GroupStartState::Started(sample),
        }
    }

    pub fn sample(&self) -> Option<u64> {
        match self.state() {
            GroupStartState::Started(sample) => Some(sample),
            _ => None,
        }
    }

    pub fn cancelled(&self) -> bool {
        matches!(
            self.state(),
            GroupStartState::Cancelled | GroupStartState::Rejected
        )
    }
}

#[cfg(feature = "test-support")]
pub mod checkpoint;
#[cfg(not(feature = "test-support"))]
mod checkpoint;

#[cfg(test)]
#[path = "../tests/voice/group_storage.rs"]
mod storage_tests;
