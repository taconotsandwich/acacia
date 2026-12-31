//! Automatic gain that brings quiet material up to full scale, after FMOD's
//! normalize: the peak envelope is followed over the fade time and the gain
//! is its inverse, up to a maximum. Input under the threshold holds the gain
//! where it is instead of pulling noise up.

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, clamp_param,
    defaults, flush_non_finite, input_samples, smoothing_coefficient, snapshot,
};

pub struct Normalize {
    values: [f32; 3],
    sample_rate: u32,
    /// The one-pole coefficient of the fade.
    coefficient: f32,
    /// The peak the input reached, released over the fade.
    envelope: f32,
    gain: f32,
}

impl Normalize {
    fn snapshot(&self) -> impl serde::Serialize {
        (
            self.values,
            self.sample_rate,
            [self.coefficient, self.envelope, self.gain],
        )
    }

    pub const FADE_MS: usize = 0;
    pub const THRESHOLD: usize = 1;
    pub const MAX_GAIN: usize = 2;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("fade_ms", 0.0, 20_000.0, 5_000.0),
        AudioEffectParameterInfo::new("threshold", 0.0, 1.0, 0.1),
        AudioEffectParameterInfo::new("max_gain", 1.0, 100_000.0, 20.0),
    ];

    pub fn new(sample_rate: u32) -> Self {
        let mut normalize = Self {
            values: defaults(Self::PARAMS),
            sample_rate,
            coefficient: 0.0,
            envelope: 0.0,
            gain: 1.0,
        };
        normalize.recompute();
        normalize
    }

    fn recompute(&mut self) {
        self.coefficient = smoothing_coefficient(self.values[Self::FADE_MS], self.sample_rate);
    }

    /// The gain for a frame whose loudest sample is `level`: the envelope
    /// rises at once and the gain drops at once, so a peak never leaves
    /// louder than full scale; both relax over the fade.
    fn gain_for(&mut self, level: f32) -> f32 {
        self.envelope = if level > self.envelope {
            level
        } else {
            self.coefficient * self.envelope + (1.0 - self.coefficient) * level
        };
        let target = if self.envelope >= self.values[Self::THRESHOLD] {
            (1.0 / self.envelope).min(self.values[Self::MAX_GAIN])
        } else {
            self.gain
        };
        self.gain = if target < self.gain {
            target
        } else {
            self.coefficient * self.gain + (1.0 - self.coefficient) * target
        };
        self.gain
    }
}

impl AudioEffectProcessor for Normalize {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let (values, sample_rate, [coefficient, envelope, gain]): ([f32; 3], u32, [f32; 3]) =
            snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || !(0.0..=1.0).contains(&coefficient)
            || ![envelope, gain].iter().all(|value| value.is_finite() && *value >= 0.0)
        {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.sample_rate = sample_rate;
        self.coefficient = coefficient;
        self.envelope = envelope;
        self.gain = gain;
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
        if sample_rate != self.sample_rate {
            self.sample_rate = sample_rate;
            self.recompute();
        }
        for frame in samples.chunks_exact_mut(channels) {
            let level = frame.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            let gain = self.gain_for(level);
            for sample in frame {
                *sample *= gain;
            }
        }
        flush_non_finite(samples);
    }
    fn reset(&mut self) {
        self.envelope = 0.0;
        self.gain = 1.0;
    }
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        self.recompute();
        true
    }
    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        crate::engine::effect_name(AudioEffectKind::Normalize)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Normalize
    }
}

#[cfg(test)]
#[path = "../tests/effects/normalize.rs"]
mod tests;
