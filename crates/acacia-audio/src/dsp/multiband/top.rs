//! The fourth band, split from the top of the high band. Splitting is only
//! flat in magnitude, not identity, so it stays out of the signal path until
//! `TOP_MIX` rises above zero: an effect that never uses it renders and saves
//! exactly as the three-band effect did.

use super::crossover::{Crossover, CrossoverState};
use super::{
    DspSnapshotError, FIRST_TOP_PARAM, MAX_CHANNELS, MultibandDynamics, defaults, dynamics_gain,
    smoothing_coefficient, snapshot,
};
use crate::dsp::snapshot::{Reader, Sequence};

pub(super) const PARAMETERS: usize = 9;
const CROSSOVER: usize = 0;
const ATTACK_MS: usize = 5;
const RELEASE_MS: usize = 6;
const MIX: usize = 8;

/// All-passes the low and mid bands at the top crossover and splits the high
/// band there, so all four bands keep one phase response and sum flat.
struct Split {
    low: Crossover,
    mid: Crossover,
    high: Crossover,
}

impl Split {
    fn new(rate: u32) -> Self {
        Self {
            low: Crossover::new(rate),
            mid: Crossover::new(rate),
            high: Crossover::new(rate),
        }
    }

    fn set_cutoff(&mut self, hz: f32) {
        self.low.set_cutoff(hz);
        self.mid.set_cutoff(hz);
        self.high.set_cutoff(hz);
    }

    fn reset(&mut self) {
        self.low.reset();
        self.mid.reset();
        self.high.reset();
    }

    fn apply(
        &mut self,
        bands: &mut [[f32; MAX_CHANNELS]; 3],
        mix: f32,
        count: usize,
        rate: u32,
    ) -> [f32; MAX_CHANNELS] {
        let [low, mid, high] = bands;
        let (low_low, low_high) = self.low.split(&low[..count], rate);
        let (mid_low, mid_high) = self.mid.split(&mid[..count], rate);
        let (high_low, top) = self.high.split(&high[..count], rate);
        for channel in 0..count {
            low[channel] =
                (1.0 - mix) * low[channel] + mix * (low_low[channel] + low_high[channel]);
            mid[channel] =
                (1.0 - mix) * mid[channel] + mix * (mid_low[channel] + mid_high[channel]);
            high[channel] = (1.0 - mix) * high[channel] + mix * high_low[channel];
        }
        std::array::from_fn(|channel| mix * top[channel])
    }
}

pub(super) struct TopBand {
    values: [f32; PARAMETERS],
    effective: [f32; PARAMETERS],
    program: Split,
    detector: Split,
    envelope: f32,
    attack: f32,
    release: f32,
    /// Frames until the delay lines hold nothing from the band after `MIX`
    /// reached zero.
    drain: usize,
}

#[derive(serde::Serialize)]
pub(super) struct TopState<S, B> {
    values: [f32; PARAMETERS],
    effective: [f32; PARAMETERS],
    drain: usize,
    crossovers: [CrossoverState<S>; 6],
    envelope: f32,
    lines: B,
    peaks: B,
}

impl TopBand {
    pub(super) fn new(rate: u32) -> Self {
        let values = Self::defaults();
        let mut band = Self {
            values,
            effective: values,
            program: Split::new(rate),
            detector: Split::new(rate),
            envelope: 0.0,
            attack: 0.0,
            release: 0.0,
            drain: 0,
        };
        band.recompute(0.0, rate);
        band
    }

    fn defaults() -> [f32; PARAMETERS] {
        defaults(&MultibandDynamics::PARAMS[FIRST_TOP_PARAM..])
    }

    pub(super) fn value(&self, index: usize) -> Option<f32> {
        self.values.get(index).copied()
    }

    pub(super) fn set_value(&mut self, index: usize, value: f32, immediate: bool) {
        self.values[index] = value;
        if immediate {
            self.effective[index] = value;
        }
    }

    pub(super) fn recompute(&mut self, high_crossover: f32, rate: u32) {
        let cutoff = self.effective[CROSSOVER].max(high_crossover);
        self.program.set_cutoff(cutoff);
        self.detector.set_cutoff(cutoff);
        self.attack = smoothing_coefficient(self.effective[ATTACK_MS], rate);
        self.release = smoothing_coefficient(self.effective[RELEASE_MS], rate);
    }

    pub(super) fn ramp(&mut self, remaining: usize) {
        for (effective, target) in self.effective.iter_mut().zip(&self.values) {
            *effective += (*target - *effective) / remaining as f32;
        }
    }

    pub(super) fn settle(&mut self) {
        self.effective = self.values;
    }

    pub(super) fn running(&self) -> bool {
        self.effective[MIX] > 0.0 || self.drain > 0
    }

    pub(super) fn split_program(
        &mut self,
        bands: &mut [[f32; MAX_CHANNELS]; 3],
        count: usize,
        rate: u32,
    ) -> [f32; MAX_CHANNELS] {
        self.program.apply(bands, self.effective[MIX], count, rate)
    }

    pub(super) fn split_detector(
        &mut self,
        bands: &mut [[f32; MAX_CHANNELS]; 3],
        count: usize,
        rate: u32,
    ) -> [f32; MAX_CHANNELS] {
        self.detector.apply(bands, self.effective[MIX], count, rate)
    }

    pub(super) fn gain(&mut self, peak: f32) -> f32 {
        dynamics_gain(
            &mut self.envelope,
            self.attack,
            self.release,
            peak,
            &self.effective[1..8],
        )
    }

    /// Advances the drain by one frame. True when the band has just emptied,
    /// and the caller should clear its delay lines too.
    pub(super) fn finish_frame(&mut self, capacity: usize) -> bool {
        if self.effective[MIX] > 0.0 {
            self.drain = capacity;
            return false;
        }
        self.drain = self.drain.saturating_sub(1);
        if self.drain > 0 {
            return false;
        }
        self.clear();
        true
    }

    fn clear(&mut self) {
        self.program.reset();
        self.detector.reset();
        self.envelope = 0.0;
    }

    pub(super) fn reset(&mut self) {
        self.clear();
        self.drain = 0;
        self.effective = self.values;
    }

    pub(super) fn reset_detector(&mut self) {
        self.detector.reset();
        self.envelope = 0.0;
    }

    /// True when nothing distinguishes this band from one that was never used,
    /// so a snapshot need not carry it.
    pub(super) fn is_pristine(&self) -> bool {
        let defaults = Self::defaults();
        self.values == defaults
            && self.effective == defaults
            && self.drain == 0
            && self.envelope == 0.0
    }

    pub(super) fn snapshot_state<B>(&self, lines: B, peaks: B) -> TopState<&[[f32; 6]], B> {
        TopState {
            values: self.values,
            effective: self.effective,
            drain: self.drain,
            crossovers: [
                self.program.low.snapshot_state(),
                self.program.mid.snapshot_state(),
                self.program.high.snapshot_state(),
                self.detector.low.snapshot_state(),
                self.detector.mid.snapshot_state(),
                self.detector.high.snapshot_state(),
            ],
            envelope: self.envelope,
            lines,
            peaks,
        }
    }

    /// Validates a saved band without touching this one. `ramping` is whether
    /// the base effect's parameter ramp is still running.
    pub(super) fn read_state<'a>(
        reader: &mut Reader<'a>,
        lines: usize,
        peaks: usize,
        capacity: usize,
        ramping: bool,
    ) -> Result<TopState<Vec<[f32; 6]>, Sequence<'a, f32>>, DspSnapshotError> {
        let state = TopState {
            values: reader.read()?,
            effective: reader.read()?,
            drain: reader.read()?,
            crossovers: reader.read()?,
            envelope: reader.read()?,
            lines: reader.samples(lines)?,
            peaks: reader.sequence(peaks, |_, value: f32| value.is_finite() && value >= 0.0)?,
        };
        let params = &MultibandDynamics::PARAMS[FIRST_TOP_PARAM..];
        if !snapshot::parameters(&state.values, params)
            || !snapshot::parameters(&state.effective, params)
            || (!ramping && state.effective != state.values)
            || state.drain > capacity
            || !state.envelope.is_finite()
            || state.envelope < 0.0
        {
            return Err(DspSnapshotError::InvalidState);
        }
        Ok(state)
    }

    /// Replaces this band with a validated one and returns its delay lines.
    pub(super) fn from_state<'a>(
        state: TopState<Vec<[f32; 6]>, Sequence<'a, f32>>,
        high_crossover: f32,
        rate: u32,
    ) -> Result<(Self, Sequence<'a, f32>, Sequence<'a, f32>), DspSnapshotError> {
        let [low, mid, high, detector_low, detector_mid, detector_high] = state.crossovers;
        let mut band = Self {
            values: state.values,
            effective: state.effective,
            program: Split {
                low: Crossover::from_snapshot_state(low)?,
                mid: Crossover::from_snapshot_state(mid)?,
                high: Crossover::from_snapshot_state(high)?,
            },
            detector: Split {
                low: Crossover::from_snapshot_state(detector_low)?,
                mid: Crossover::from_snapshot_state(detector_mid)?,
                high: Crossover::from_snapshot_state(detector_high)?,
            },
            envelope: state.envelope,
            attack: 0.0,
            release: 0.0,
            drain: state.drain,
        };
        band.recompute(high_crossover, rate);
        Ok((band, state.lines, state.peaks))
    }
}
