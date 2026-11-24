use super::*;

use crate::analysis::snapshot;
use acacia_audio_effects::DspSnapshotError;

use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State<W = Vec<f64>, S = Vec<KState>, H = Vec<PeakHistory>, I = Integrator> {
    sample_rate: u32,
    channels: usize,
    weights: W,
    weighting: KWeighting,
    states: S,
    true_peak: TruePeak,
    histories: H,
    integrator: I,
    block_frames: usize,
    block_filled: usize,
    block_power: f64,
    peak: f32,
    dsp_sample: u64,
    sequence: u64,
    published_sample: u64,
    published_rate: u32,
    levels: [u32; 9],
    reset: bool,
}
}

impl LoudnessAnalyzer {
    test_access! {
        fn snapshot(&self) -> State<&[f64], &[KState], &[PeakHistory], &Integrator> {
            State {
                sample_rate: self.sample_rate,
                channels: self.channels,
                weights: &self.channel_weights,
                weighting: self.weighting,
                states: &self.states,
                true_peak: self.true_peak,
                histories: &self.histories,
                integrator: &self.integrator,
                block_frames: self.block_frames,
                block_filled: self.block_filled,
                block_power: self.block_power,
                peak: self.peak,
                dsp_sample: self.dsp_sample,
                sequence: self.shared.sequence.load(Ordering::Relaxed),
                published_sample: self.shared.dsp_sample.load(Ordering::Relaxed),
                published_rate: self.shared.sample_rate.load(Ordering::Relaxed),
                levels: self
                    .shared
                    .levels
                    .each_ref()
                    .map(|value| value.load(Ordering::Relaxed)),
                reset: self.shared.reset_requested.load(Ordering::Acquire),
            }
        }
    }

    pub(super) fn saved_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.name(), self.snapshot())
    }
    pub(super) fn write_saved(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.name(), self.snapshot(), output)
    }
    pub(super) fn restore_saved(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let state: State = snapshot::read(self.name(), input)?;
        if !(1..=384000).contains(&state.sample_rate)
            || state.channels != self.channels
            || state.weights != self.channel_weights
            || !state.weighting.valid()
            || state.states.len() != MAX_CHANNELS
            || !state.states.iter().all(KState::valid)
            || state.histories.len() != MAX_CHANNELS
            || !state.true_peak.valid(state.sample_rate)
            || !state
                .histories
                .iter()
                .all(|history| state.true_peak.valid_history(history))
            || !state.integrator.valid()
            || state.block_frames != (state.sample_rate / BLOCKS_PER_SECOND).max(1) as usize
            || state.block_filled >= state.block_frames
            || !state.block_power.is_finite()
            || state.block_power < 0.0
            || !state.peak.is_finite()
            || state.peak < 0.0
            || state.sequence & 1 != 0
            || (state.sequence != 0 && !(1..=384000).contains(&state.published_rate))
            || state.levels.iter().any(|bits| {
                f32::from_bits(*bits).is_nan() || f32::from_bits(*bits) == f32::INFINITY
            })
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.sample_rate = state.sample_rate;
        self.weighting = state.weighting;
        self.states.copy_from_slice(&state.states);
        self.true_peak = state.true_peak;
        self.histories.copy_from_slice(&state.histories);
        self.integrator = state.integrator;
        self.block_frames = state.block_frames;
        self.block_filled = state.block_filled;
        self.block_power = state.block_power;
        self.peak = state.peak;
        self.dsp_sample = state.dsp_sample;
        for (to, from) in self
            .shared
            .histogram
            .iter()
            .zip(self.integrator.histogram())
        {
            to.store(*from, Ordering::Relaxed);
        }
        for (to, from) in self.shared.levels.iter().zip(state.levels) {
            to.store(from, Ordering::Relaxed);
        }
        self.shared
            .sample_rate
            .store(state.published_rate, Ordering::Relaxed);
        self.shared
            .dsp_sample
            .store(state.published_sample, Ordering::Relaxed);
        self.shared
            .sequence
            .store(state.sequence, Ordering::Release);
        self.shared
            .reset_requested
            .store(state.reset, Ordering::Release);
        self.recording.used();
        Ok(())
    }
}
