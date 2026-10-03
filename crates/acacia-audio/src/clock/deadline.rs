use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use super::{BeatClock, DspClock, Quantization};
use crate::{AudioCommand, AudioError, AudioState, state::command_sink::CommandSink};
mod recording;
pub(crate) use recording::ReplaySchedule;
pub use recording::{RecordedDeadline, RecordedDeadlineUpdate, RecordedScheduledTime};

/// An absolute sample or a retained position on a musical clock.
#[derive(Clone, Debug, PartialEq)]
pub enum ScheduledTime {
    DspSample(u64),
    Musical(MusicalTime),
}

impl ScheduledTime {
    /// Last deadline accepted by the renderer. A queued tempo edit becomes
    /// visible when the renderer consumes its command, before the next block.
    pub fn dsp_sample(&self) -> u64 {
        match self {
            Self::DspSample(sample) => *sample,
            Self::Musical(time) => time
                .point
                .sample
                .load(Ordering::Acquire)
                .saturating_add(time.offset_frames),
        }
    }

    pub(crate) fn trigger(&self) {
        if let Self::Musical(time) = self {
            time.point.triggered.store(true, Ordering::Release);
        }
    }

    pub(crate) fn validate(&self, state: &AudioState) -> Result<(), AudioError> {
        self.validate_clock(&state.clock_handle(), state.schedule_generation())
    }

    pub(crate) fn validate_clock(
        &self,
        clock: &Arc<DspClock>,
        generation: u64,
    ) -> Result<(), AudioError> {
        if let Self::Musical(time) = self
            && (!Arc::ptr_eq(&time.point.clock, clock) || time.point.generation != generation)
        {
            return Err(invalid("belongs to another audio runtime"));
        }
        Ok(())
    }

    pub(crate) fn offset_frames(&self, frames: u64) -> Self {
        match self {
            Self::DspSample(sample) => Self::DspSample(sample.saturating_add(frames)),
            Self::Musical(time) => Self::Musical(MusicalTime {
                point: Arc::clone(&time.point),
                offset_frames: time.offset_frames.saturating_add(frames),
            }),
        }
    }
}

impl From<u64> for ScheduledTime {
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
struct Deadline {
    id: u64,
    beat: f64,
    sample: AtomicU64,
    triggered: AtomicBool,
    clock: Arc<DspClock>,
    generation: u64,
}

#[derive(Default)]
pub(super) struct Deadlines {
    points: Vec<Weak<Deadline>>,
    sink: Option<CommandSink>,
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
        self.points.retain(|point| {
            point
                .upgrade()
                .is_some_and(|point| !point.triggered.load(Ordering::Acquire))
        });
    }

    pub(super) fn publish(&mut self, clock: &BeatClock) -> Result<(), AudioError> {
        self.prune();
        let points: Box<[_]> = self
            .points
            .iter()
            .filter_map(Weak::upgrade)
            .map(|point| {
                let sample = clock.sample_for_beat(point.beat);
                (point, sample)
            })
            .collect();
        if !points.is_empty() {
            self.sink
                .as_ref()
                .expect("scheduled points have a command sink")
                .send(AudioCommand::UpdateMusicalDeadlines(DeadlineUpdate(points)))?;
        }
        Ok(())
    }
}

/// Prepared on the control thread and reclaimed there after publication.
#[derive(Debug)]
pub struct DeadlineUpdate(Box<[(Arc<Deadline>, u64)]>);

impl DeadlineUpdate {
    pub(crate) fn apply(&self) {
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
        state: &AudioState,
        quantization: Quantization,
    ) -> Result<ScheduledTime, AudioError> {
        let beat = self.quantized_beat(quantization)?;
        self.schedule_beat(state, beat)
    }

    pub(crate) fn quantized_beat(&self, quantization: Quantization) -> Result<f64, AudioError> {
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

    /// Retain a finite, nonnegative beat position. Future tempo edits move its
    /// deadline until its first rendered use; meter and tick edits do not move
    /// an already selected beat. At most 4096 untriggered positions can be held.
    pub fn schedule_beat(
        &mut self,
        state: &AudioState,
        beat: f64,
    ) -> Result<ScheduledTime, AudioError> {
        self.retain_beat(
            state.clock_handle(),
            state.command_sink(),
            state.schedule_generation(),
            beat,
        )
    }

    pub(crate) fn retain_beat(
        &mut self,
        clock: Arc<DspClock>,
        sink: CommandSink,
        generation: u64,
        beat: f64,
    ) -> Result<ScheduledTime, AudioError> {
        if !beat.is_finite() || beat < 0.0 {
            return Err(invalid("beat must be finite and nonnegative"));
        }
        if !self.uses_clock(&clock) {
            return Err(invalid("clock belongs to another audio runtime"));
        }
        self.deadlines.prune();
        if self.deadlines.points.len() >= 4096 {
            return Err(invalid(
                "at most 4096 pending musical positions are supported",
            ));
        }
        let point = Arc::new(Deadline {
            id: recording::next_id(),
            beat,
            sample: AtomicU64::new(self.sample_for_beat(beat)),
            triggered: AtomicBool::new(false),
            clock,
            generation,
        });
        self.deadlines.sink = Some(sink);
        self.deadlines.points.push(Arc::downgrade(&point));
        Ok(ScheduledTime::Musical(MusicalTime {
            point,
            offset_frames: 0,
        }))
    }
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "musical schedule",
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/clock/deadline.rs"]
mod tests;
