use crate::clock::beat_clock::{BeatClock, BeatClockInternal, SharedMusicalSchedule};
use crate::ports::{DeadlineSink, ScheduleHost};
use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use super::{DspClock, Quantization};

use acacia_audio_core::AudioError;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes, buffer::DspBuffer, vector::DspVec};
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};

#[cfg(feature = "test-support")]
pub mod recording;
#[cfg(not(feature = "test-support"))]
mod recording;

pub use recording::ReplaySchedule;

pub use recording::{RecordedDeadline, RecordedDeadlineUpdate, RecordedScheduledTime};

/// An absolute sample or a retained position on a musical clock.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum AudioScheduledTime {
    DspSample(u64),
    Musical(MusicalTime),
}

impl AudioScheduledTime {
    /// Last deadline accepted by the renderer. A queued tempo edit becomes
    /// visible when the renderer consumes its command, before the next block.
    pub fn deadline_sample(&self) -> u64 {
        match self {
            Self::DspSample(sample) => *sample,
            Self::Musical(time) => time
                .point
                .sample
                .load(Ordering::Acquire)
                .saturating_add(time.offset_frames),
        }
    }
}

impl From<u64> for AudioScheduledTime {
    fn from(sample: u64) -> Self {
        Self::DspSample(sample)
    }
}

/// Created by `BeatClock::schedule_beat`. Clones share one musical boundary;
/// its first rendered use freezes it for all consumers. Dropping the clock
/// freezes outstanding boundaries at their last accepted deadlines.
#[derive(Clone, Debug)]
pub struct MusicalTime {
    point: Arc<Deadline>,
    offset_frames: u64,
}

impl PartialEq for MusicalTime {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.point, &other.point) && self.offset_frames == other.offset_frames
    }
}
#[derive(Debug)]
pub struct Deadline {
    id: u64,
    beat: f64,
    sample: AtomicU64,
    triggered: AtomicBool,
    clock: Arc<DspClock>,
    generation: u64,
    _storage: MemoryReservation,
}

impl Deadline {
    fn new(
        record: RecordedDeadline,
        clock: Arc<DspClock>,
        generation: u64,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let storage = memory.reserve(AudioMemoryCategory::Dsp, arc_storage_bytes::<Self>() as u64)?;
        Ok(Arc::new(Self {
            id: record.id,
            beat: record.beat,
            sample: AtomicU64::new(record.sample),
            triggered: AtomicBool::new(record.triggered),
            clock,
            generation,
            _storage: storage,
        }))
    }
}

#[derive(Default)]
pub(super) struct Deadlines {
    points: DspVec<Arc<Deadline>>,
    sink: Option<Arc<dyn DeadlineSink>>,
}

impl std::fmt::Debug for Deadlines {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deadlines")
            .field("count", &self.points.len())
            .finish_non_exhaustive()
    }
}

impl Deadlines {
    fn prune(&mut self) {
        self.points
            .retain(|point| Arc::strong_count(point) > 1 && !point.triggered.load(Ordering::Acquire));
    }

    pub(super) fn publish(&mut self, clock: &BeatClock) -> Result<(), AudioError> {
        self.prune();
        if self.points.is_empty() {
            return Ok(());
        }
        let sink = self.sink.as_ref().expect("scheduled points have a command sink");
        let points = DspBuffer::try_from_fn(self.points.len(), sink.memory(), |index| {
            let point = &self.points[index];
            Ok((Arc::clone(point), clock.sample_for_beat(point.beat)))
        })?;
        sink.publish_deadline_update(DeadlineUpdate(points))?;
        Ok(())
    }
}

/// Prepared on the control thread and reclaimed there after publication.
#[derive(Debug)]
pub struct DeadlineUpdate(DspBuffer<(Arc<Deadline>, u64)>);

impl DeadlineUpdate {
    pub fn apply(&self) {
        for (point, sample) in &self.0 {
            if !point.triggered.load(Ordering::Acquire) {
                point.sample.store(*sample, Ordering::Release);
            }
        }
    }
}

impl BeatClock {
    /// Retain the first grid position at or after now. Tempo edits move its
    /// deadline until first rendered use. Immediate is not a musical grid;
    /// use an absolute sample or omit the playback deadline for that case.
    pub fn schedule_quantized(
        &mut self,
        state: &(impl ScheduleHost + ?Sized),
        quantization: Quantization,
    ) -> Result<AudioScheduledTime, AudioError> {
        let beat = self.quantized_beat(quantization)?;
        self.schedule_beat(state, beat)
    }

    /// Retain a finite, nonnegative beat position. Future tempo edits move its
    /// deadline until its first rendered use; meter and tick edits do not move
    /// an already selected beat. At most 4096 untriggered positions can be held.
    pub fn schedule_beat(
        &mut self,
        state: &(impl ScheduleHost + ?Sized),
        beat: f64,
    ) -> Result<AudioScheduledTime, AudioError> {
        self.retain_beat(
            state.clock_handle(),
            state.deadline_sink(),
            state.schedule_generation(),
            beat,
        )
    }
}
fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "musical schedule",
        reason,
    }
}

pub trait ScheduledTimeInternal: Sized {
    fn offset_frames(&self, frames: u64) -> Self;

    fn trigger(&self);

    fn validate(&self, state: &(impl ScheduleHost + ?Sized)) -> Result<(), AudioError>;

    fn validate_clock(&self, clock: &Arc<DspClock>, generation: u64) -> Result<(), AudioError>;
}

impl ScheduledTimeInternal for AudioScheduledTime {
    fn offset_frames(&self, frames: u64) -> Self {
        match self {
            Self::DspSample(sample) => Self::DspSample(sample.saturating_add(frames)),
            Self::Musical(time) => Self::Musical(MusicalTime {
                point: Arc::clone(&time.point),
                offset_frames: time.offset_frames.saturating_add(frames),
            }),
        }
    }

    fn trigger(&self) {
        if let Self::Musical(time) = self {
            time.point.triggered.store(true, Ordering::Release);
        }
    }

    fn validate(&self, state: &(impl ScheduleHost + ?Sized)) -> Result<(), AudioError> {
        self.validate_clock(&state.clock_handle(), state.schedule_generation())
    }

    fn validate_clock(&self, clock: &Arc<DspClock>, generation: u64) -> Result<(), AudioError> {
        if let Self::Musical(time) = self
            && (!Arc::ptr_eq(&time.point.clock, clock) || time.point.generation != generation)
        {
            return Err(invalid("belongs to another audio runtime"));
        }
        Ok(())
    }
}

pub trait BeatClockSchedulingInternal: Sized {
    fn quantized_beat(&self, quantization: Quantization) -> Result<f64, AudioError>;

    fn retain_beat(
        &mut self,
        clock: Arc<DspClock>,
        sink: Arc<dyn DeadlineSink>,
        generation: u64,
        beat: f64,
    ) -> Result<AudioScheduledTime, AudioError>;
}

impl SharedMusicalSchedule {
    pub(super) fn retain_beat(
        &mut self,
        clock: Arc<DspClock>,
        sink: Arc<dyn DeadlineSink>,
        generation: u64,
        beat: f64,
        sample: u64,
    ) -> Result<AudioScheduledTime, AudioError> {
        self.deadlines.prune();
        if self.deadlines.points.len() >= 4096 {
            return Err(invalid("at most 4096 pending musical positions are supported"));
        }
        let insertion = self
            .deadlines
            .points
            .prepare_insert(self.deadlines.points.len(), 1, sink.memory())?;
        let point = Deadline::new(
            RecordedDeadline {
                id: recording::next_id(),
                beat,
                sample,
                triggered: false,
            },
            clock,
            generation,
            sink.memory(),
        )?;
        insertion.commit(std::iter::once(Arc::clone(&point)));
        self.deadlines.sink = Some(sink);
        Ok(AudioScheduledTime::Musical(MusicalTime {
            point,
            offset_frames: 0,
        }))
    }
}

impl BeatClockSchedulingInternal for BeatClock {
    fn quantized_beat(&self, quantization: Quantization) -> Result<f64, AudioError> {
        if matches!(
            quantization,
            Quantization::NextBeatMultiple(0) | Quantization::NextNoteDivision(0)
        ) {
            return Err(invalid("grid multiple must be nonzero"));
        }
        self.quantized_position(quantization, self.clock_sample())
            .map(|(beat, _)| beat)
            .ok_or_else(|| invalid("quantized schedule requires a musical grid"))
    }

    fn retain_beat(
        &mut self,
        clock: Arc<DspClock>,
        sink: Arc<dyn DeadlineSink>,
        generation: u64,
        beat: f64,
    ) -> Result<AudioScheduledTime, AudioError> {
        if !beat.is_finite() || beat < 0.0 {
            return Err(invalid("beat must be finite and nonnegative"));
        }
        if !self.uses_clock(&clock) {
            return Err(invalid("clock belongs to another audio runtime"));
        }
        let sample = self.sample_for_beat(beat);
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .retain_beat(clock, sink, generation, beat, sample)
    }
}

#[cfg(test)]
#[path = "../tests/clock/deadline.rs"]
mod tests;
