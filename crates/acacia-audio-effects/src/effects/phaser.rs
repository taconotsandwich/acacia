use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, flush_non_finite, input_samples, snapshot,
};

const STAGES: usize = 6;

pub struct Phaser {
    values: [f32; 5],
    state: [[f32; STAGES]; MAX_CHANNELS],
    feedback: [f32; MAX_CHANNELS],
    phase: f32,
    sample_rate: u32,
}

impl Phaser {
    fn snapshot(&self) -> impl serde::Serialize + '_ {
        (
            self.values,
            self.state.as_slice(),
            self.feedback.as_slice(),
            self.phase,
            self.sample_rate,
        )
    }

    pub const RATE_HZ: usize = 0;
    pub const LOW_HZ: usize = 1;
    pub const HIGH_HZ: usize = 2;
    pub const FEEDBACK: usize = 3;
    pub const MIX: usize = 4;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("rate_hz", 0.01, 10.0, 0.4),
        AudioEffectParameterInfo::new("low_hz", 20.0, 10_000.0, 100.0),
        AudioEffectParameterInfo::new("high_hz", 20.0, 20_000.0, 2_500.0),
        AudioEffectParameterInfo::new("feedback", -0.9, 0.9, 0.3),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 0.5),
    ];
    pub fn new(sample_rate: u32) -> Self {
        Self {
            values: defaults(Self::PARAMS),
            state: [[0.0; STAGES]; MAX_CHANNELS],
            feedback: [0.0; MAX_CHANNELS],
            phase: 0.0,
            sample_rate: sample_rate.max(1),
        }
    }
}

impl AudioEffectProcessor for Phaser {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let (values, state, feedback, phase, sample_rate): ([f32; 5], Vec<[f32; STAGES]>, Vec<f32>, f32, u32) =
            snapshot::read(self.kind(), input)?;
        let state: [[f32; STAGES]; MAX_CHANNELS] = state
            .try_into()
            .map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        let feedback: [f32; MAX_CHANNELS] = feedback
            .try_into()
            .map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || !(0.0..1.0).contains(&phase)
            || sample_rate == 0
            || !state.iter().flatten().chain(&feedback).all(|value| value.is_finite())
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.state = state;
        self.feedback = feedback;
        self.phase = phase;
        self.sample_rate = sample_rate;
        Ok(())
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        _sidechain: Option<crate::effects::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        self.sample_rate = sample_rate.max(1);
        let rate = self.sample_rate as f32;
        for frame in samples.chunks_exact_mut(channels) {
            let lfo = 0.5 + 0.5 * (std::f32::consts::TAU * self.phase).sin();
            let cutoff = self.values[Self::LOW_HZ] * (self.values[Self::HIGH_HZ] / self.values[Self::LOW_HZ]).powf(lfo);
            let mut coefficients = [0.0; STAGES];
            for (stage, coefficient) in coefficients.iter_mut().enumerate() {
                let frequency = (cutoff * 1.3f32.powi(stage as i32)).min(rate * 0.45);
                let tangent = (std::f32::consts::PI * frequency / rate).tan();
                *coefficient = (1.0 - tangent) / (1.0 + tangent);
            }
            for ((sample, state), feedback) in frame.iter_mut().zip(&mut self.state).zip(&mut self.feedback) {
                let mut wet = *sample + *feedback * self.values[Self::FEEDBACK];
                for (memory, coefficient) in state.iter_mut().zip(coefficients) {
                    let next = wet * -coefficient + *memory;
                    *memory = wet + coefficient * next;
                    wet = next;
                }
                if wet.is_finite() && state.iter().all(|value| value.is_finite()) {
                    *feedback = wet;
                    *sample = *sample * (1.0 - self.values[Self::MIX]) + wet * self.values[Self::MIX];
                } else {
                    state.fill(0.0);
                    *feedback = 0.0;
                    *sample = 0.0;
                }
            }
            self.phase = (self.phase + self.values[Self::RATE_HZ] / rate).fract();
        }
        flush_non_finite(samples);
    }
    fn reset(&mut self) {
        self.state.fill([0.0; STAGES]);
        self.feedback.fill(0.0);
        self.phase = 0.0;
    }
    fn tail_samples(&self) -> usize {
        self.tail_samples_with_params(&[])
    }
    fn tail_samples_with_params(&self, ranges: &[super::AudioEffectParameterRange]) -> usize {
        if super::tail::bounds(Self::PARAMS, ranges, Self::MIX, self.values[Self::MIX]).1 == 0.0 {
            0
        } else {
            self.sample_rate as usize * 2
        }
    }
    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Phaser)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Phaser
    }
}
