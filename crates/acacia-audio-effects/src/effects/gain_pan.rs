//! Gain in decibels and a constant-power stereo balance.

use std::f32::consts::FRAC_PI_4;

use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, clamp_param,
    db_to_gain, defaults, flush_non_finite, input_samples, snapshot,
};

pub struct Gain {
    values: [f32; 1],
    linear: f32,
}

impl Gain {
    pub const GAIN_DB: usize = 0;
    pub const PARAMS: &'static [AudioEffectParameterInfo] =
        &[AudioEffectParameterInfo::new("gain_db", -80.0, 24.0, 0.0)];

    pub fn new() -> Self {
        let mut gain = Self {
            values: defaults(Self::PARAMS),
            linear: 1.0,
        };
        gain.recompute();
        gain
    }

    fn recompute(&mut self) {
        self.linear = db_to_gain(self.values[Self::GAIN_DB]);
    }
}

impl Default for Gain {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEffectProcessor for Gain {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), (self.values, self.linear))
    }

    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), (self.values, self.linear), output)
    }

    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let (values, linear): ([f32; 1], f32) = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS) || !linear.is_finite() || linear < 0.0 {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.linear = linear;
        Ok(())
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _sample_rate: u32,
        _sidechain: Option<crate::effects::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        for sample in samples.iter_mut() {
            *sample *= self.linear;
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {}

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
        crate::engine::effect_name(AudioEffectKind::Gain)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Gain
    }
}

/// A stereo balance; any other channel count passes through.
pub struct Pan {
    values: [f32; 1],
    left: f32,
    right: f32,
}

impl Pan {
    pub const PAN: usize = 0;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[AudioEffectParameterInfo::new("pan", -1.0, 1.0, 0.0)];

    pub fn new() -> Self {
        let mut pan = Self {
            values: defaults(Self::PARAMS),
            left: 1.0,
            right: 1.0,
        };
        pan.recompute();
        pan
    }

    fn recompute(&mut self) {
        let theta = (self.values[Self::PAN] + 1.0) * FRAC_PI_4;
        self.left = theta.cos();
        self.right = theta.sin();
    }
}

impl Default for Pan {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEffectProcessor for Pan {
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), (self.values, self.left, self.right))
    }

    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), (self.values, self.left, self.right), output)
    }

    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        let (values, left, right): ([f32; 1], f32, f32) = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS) || !left.is_finite() || !right.is_finite() {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.values = values;
        self.left = left;
        self.right = right;
        Ok(())
    }

    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _sample_rate: u32,
        _sidechain: Option<crate::effects::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        if channels == 2 {
            for frame in samples.as_chunks_mut::<2>().0 {
                frame[0] *= self.left;
                frame[1] *= self.right;
            }
        }
        flush_non_finite(samples);
    }

    fn reset(&mut self) {}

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
        crate::engine::effect_name(AudioEffectKind::Pan)
    }

    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Pan
    }
}

#[cfg(test)]
#[path = "../tests/effects/gain_pan/mod.rs"]
mod tests;
