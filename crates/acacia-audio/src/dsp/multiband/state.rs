use super::*;
use crate::dsp::biquad::FilterState;

#[derive(serde::Serialize, serde::Deserialize)]
struct CrossoverState<S> {
    low: [FilterState<S>; 2],
    high: [FilterState<S>; 2],
}

impl Crossover {
    fn snapshot_state(&self) -> CrossoverState<&[[f32; 2]]> {
        CrossoverState {
            low: self.low.each_ref().map(LowPass::snapshot_state),
            high: self.high.each_ref().map(HighPass::snapshot_state),
        }
    }

    fn from_snapshot_state(saved: CrossoverState<Vec<[f32; 2]>>) -> Result<Self, DspSnapshotError> {
        let [low_a, low_b] = saved.low;
        let [high_a, high_b] = saved.high;
        Ok(Self {
            low: [
                LowPass::from_snapshot_state(low_a)?,
                LowPass::from_snapshot_state(low_b)?,
            ],
            high: [
                HighPass::from_snapshot_state(high_a)?,
                HighPass::from_snapshot_state(high_b)?,
            ],
        })
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct MultibandState<S> {
    values: [f32; 23],
    sample_rate: u32,
    channels: usize,
    crossovers: [CrossoverState<S>; 3],
    envelopes: [f32; 3],
    attack: [f32; 3],
    release: [f32; 3],
}

impl MultibandDynamics {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        MultibandState {
            values: self.values,
            sample_rate: self.sample_rate,
            channels: self.channels,
            crossovers: [
                self.lower.snapshot_state(),
                self.upper.snapshot_state(),
                self.low_phase.snapshot_state(),
            ],
            envelopes: self.envelopes,
            attack: self.attack,
            release: self.release,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let saved: MultibandState<Vec<[f32; 2]>> = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&saved.values, Self::PARAMS)
            || !saved
                .envelopes
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
            || !saved
                .attack
                .iter()
                .chain(&saved.release)
                .all(|value| (0.0..=1.0).contains(value))
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let [lower, upper, low_phase] = saved.crossovers;
        let lower = Crossover::from_snapshot_state(lower)?;
        let upper = Crossover::from_snapshot_state(upper)?;
        let low_phase = Crossover::from_snapshot_state(low_phase)?;
        self.values = saved.values;
        self.sample_rate = saved.sample_rate;
        self.channels = saved.channels;
        self.lower = lower;
        self.upper = upper;
        self.low_phase = low_phase;
        self.envelopes = saved.envelopes;
        self.attack = saved.attack;
        self.release = saved.release;
        Ok(())
    }
}
