use super::{DspSnapshotError, MAX_CHANNELS};
use std::f32::consts::{PI, SQRT_2};

pub(super) struct Crossover {
    cutoff: f32,
    sample_rate: u32,
    coefficients: [f32; 3],
    state: [[f32; 6]; MAX_CHANNELS],
}

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct CrossoverState<S> {
    cutoff: f32,
    sample_rate: u32,
    state: S,
}

impl Crossover {
    pub(super) fn new(sample_rate: u32) -> Self {
        let mut filter = Self {
            cutoff: 1000.0,
            sample_rate,
            coefficients: [0.0; 3],
            state: [[0.0; 6]; MAX_CHANNELS],
        };
        filter.set_cutoff(1000.0);
        filter
    }

    pub(super) fn set_cutoff(&mut self, hz: f32) {
        self.cutoff = hz;
        let rate = self.sample_rate.max(1) as f32;
        let g = (PI * hz.min(0.49 * rate) / rate).tan();
        let a1 = (1.0 + g * (g + SQRT_2)).recip();
        self.coefficients = [a1, g * a1, g * g * a1];
    }

    pub(super) fn split(
        &mut self,
        input: &[f32],
        rate: u32,
    ) -> ([f32; MAX_CHANNELS], [f32; MAX_CHANNELS]) {
        if self.sample_rate != rate {
            self.sample_rate = rate;
            self.set_cutoff(self.cutoff);
        }
        let mut low = [0.0; MAX_CHANNELS];
        let mut high = [0.0; MAX_CHANNELS];
        for (channel, &sample) in input.iter().take(MAX_CHANNELS).enumerate() {
            let state = &mut self.state[channel];
            let stages: &mut [[f32; 2]; 3] = state.as_chunks_mut::<2>().0.try_into().unwrap();
            let [first, lower, upper] = stages;
            let (lo, hi) = Self::stage(self.coefficients, sample, first);
            low[channel] = Self::stage(self.coefficients, lo, lower).0;
            high[channel] = Self::stage(self.coefficients, hi, upper).1;
            if !low[channel].is_finite()
                || !high[channel].is_finite()
                || !state.iter().all(|value| value.is_finite())
            {
                state.fill(0.0);
                low[channel] = 0.0;
                high[channel] = 0.0;
            }
        }
        (low, high)
    }

    // Trapezoidal state-variable Butterworth section. The integrator states
    // retain their meaning during cutoff ramps, unlike a DF2 coefficient sum.
    // https://cytomic.com/files/dsp/SvfLinearTrapOptimised2.pdf
    fn stage([a1, a2, a3]: [f32; 3], sample: f32, state: &mut [f32; 2]) -> (f32, f32) {
        let difference = sample - state[1];
        let band = a1 * state[0] + a2 * difference;
        let low = state[1] + a2 * state[0] + a3 * difference;
        state[0] = 2.0 * band - state[0];
        state[1] = 2.0 * low - state[1];
        (low, sample - SQRT_2 * band - low)
    }

    pub(super) fn reset(&mut self) {
        self.state.fill([0.0; 6]);
    }

    pub(super) fn snapshot_state(&self) -> CrossoverState<&[[f32; 6]]> {
        CrossoverState {
            cutoff: self.cutoff,
            sample_rate: self.sample_rate,
            state: &self.state,
        }
    }

    pub(super) fn from_snapshot_state(
        saved: CrossoverState<Vec<[f32; 6]>>,
    ) -> Result<Self, DspSnapshotError> {
        if !(10.0..=20_000.0).contains(&saved.cutoff)
            || !saved.state.iter().flatten().all(|value| value.is_finite())
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let mut filter = Self::new(saved.sample_rate);
        filter.set_cutoff(saved.cutoff);
        filter.state = saved
            .state
            .try_into()
            .map_err(|_| DspSnapshotError::InvalidState)?;
        Ok(filter)
    }
}
