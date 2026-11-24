use super::*;

use crate::analysis::snapshot;
use acacia_audio_effects::DspSnapshotError;

use serde::{Deserialize, Serialize};
test_access! {

#[derive(Serialize, Deserialize)]
struct State {
    options: EnvelopeOptions,
    sample_rate: u32,
    attack: f64,
    release: f64,
    level: f64,
    since_hop: usize,
    dsp_sample: u64,
    sequence: u64,
    published_level: u32,
    published_rate: u32,
    published_sample: u64,
    reset: bool,
}
}

impl EnvelopeAnalyzer {
    test_access! {
        fn snapshot(&self) -> State {
            State {
                options: self.options,
                sample_rate: self.sample_rate,
                attack: self.attack,
                release: self.release,
                level: self.level,
                since_hop: self.since_hop,
                dsp_sample: self.dsp_sample,
                sequence: self.shared.sequence.load(Ordering::Relaxed),
                published_level: self.shared.level.load(Ordering::Relaxed),
                published_rate: self.shared.sample_rate.load(Ordering::Relaxed),
                published_sample: self.shared.dsp_sample.load(Ordering::Relaxed),
                reset: self.shared.reset.load(Ordering::Acquire),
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
        let published = f32::from_bits(state.published_level);
        if state.options != self.options
            || !(1..=384000).contains(&state.sample_rate)
            || ![state.attack, state.release]
                .iter()
                .all(|value| value.is_finite() && (0.0..=1.0).contains(value))
            || !state.level.is_finite()
            || state.level < 0.0
            || state.since_hop >= self.options.hop_size
            || state.sequence & 1 != 0
            || !published.is_finite()
            || published < 0.0
            || (state.sequence != 0 && !(1..=384000).contains(&state.published_rate))
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.sample_rate = state.sample_rate;
        self.attack = state.attack;
        self.release = state.release;
        self.level = state.level;
        self.since_hop = state.since_hop;
        self.dsp_sample = state.dsp_sample;
        self.shared
            .level
            .store(state.published_level, Ordering::Relaxed);
        self.shared
            .sample_rate
            .store(state.published_rate, Ordering::Relaxed);
        self.shared
            .dsp_sample
            .store(state.published_sample, Ordering::Relaxed);
        self.shared
            .sequence
            .store(state.sequence, Ordering::Release);
        self.shared.reset.store(state.reset, Ordering::Release);
        self.recording.used();
        Ok(())
    }
}
