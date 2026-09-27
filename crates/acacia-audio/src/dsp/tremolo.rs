use super::{DspEffect, DspEffectKind, DspParam, clamp_param, defaults, input_samples};

pub struct Tremolo {
    values: [f32; 2],
    phase: f32,
}

impl Tremolo {
    pub const RATE_HZ: usize = 0;
    pub const DEPTH: usize = 1;
    pub const PARAMS: &'static [DspParam] = &[
        DspParam::new("rate_hz", 0.01, 20.0, 4.0),
        DspParam::new("depth", 0.0, 1.0, 0.5),
    ];
    pub fn new() -> Self {
        Self {
            values: defaults(Self::PARAMS),
            phase: 0.0,
        }
    }
}

impl Default for Tremolo {
    fn default() -> Self {
        Self::new()
    }
}

impl DspEffect for Tremolo {
    fn process(&mut self, buffer: &mut [f32], frames: usize, channels: usize, sample_rate: u32) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        for frame in samples.chunks_exact_mut(channels) {
            let gain = 1.0
                - self.values[Self::DEPTH]
                    * (0.5 + 0.5 * (std::f32::consts::TAU * self.phase).sin());
            for sample in frame {
                *sample *= gain;
            }
            self.phase =
                (self.phase + self.values[Self::RATE_HZ] / sample_rate.max(1) as f32).fract();
        }
    }
    fn reset(&mut self) {
        self.phase = 0.0;
    }
    fn tail_samples(&self) -> usize {
        0
    }
    fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::dsp::DspValue<'_>> {
        (self.values.get(index).copied()).map(Into::into)
    }
    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }
    fn name(&self) -> &'static str {
        DspEffectKind::Tremolo.name()
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::Tremolo
    }
}
