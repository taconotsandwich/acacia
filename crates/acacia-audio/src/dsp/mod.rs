//! Bus effects: the allocation-free processing trait every effect implements,
//! the parameter tables the mixer, the config and the managed bindings share,
//! and the helpers the effects build on.

pub mod biquad;
pub mod bitcrusher;
pub mod chain;
pub mod config;
#[cfg(feature = "convolution")]
pub mod convolution;
pub mod delay;
pub mod distortion;
pub mod dynamics;
pub mod eq;
pub mod gain_pan;
pub mod modulated_delay;
pub mod phaser;
pub mod pitch_shift;
pub mod reverb;
pub mod tremolo;

pub use biquad::{BandPass, HighPass, HighShelf, LowPass, LowShelf, Notch, Peaking};
pub use bitcrusher::Bitcrusher;
pub use config::DspEffectConfig;
#[cfg(feature = "convolution")]
pub use convolution::ConvolutionReverb;
pub use delay::Delay;
pub use distortion::Distortion;
pub use dynamics::{Compressor, Gate, Limiter};
pub use eq::Eq;
pub use gain_pan::{Gain, Pan};
pub use modulated_delay::{Chorus, Flanger};
pub use phaser::Phaser;
pub use pitch_shift::PitchShift;
pub use reverb::Reverb;
pub use tremolo::Tremolo;

/// The most channels an effect keeps per-channel state for. Channels beyond
/// it pass through untouched.
pub const MAX_CHANNELS: usize = 8;

/// One runtime parameter of an effect. `set_param` clamps into `min..=max`
/// and a constructor starts the value at `default`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DspParam {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

impl DspParam {
    pub const fn new(name: &'static str, min: f32, max: f32, default: f32) -> Self {
        Self {
            name,
            min,
            max,
            default,
        }
    }
}

/// Every effect the audio stack has or will have; the config tag and the
/// managed `AudioEffectType` enum mirror it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DspEffectKind {
    LowPass,
    HighPass,
    BandPass,
    Notch,
    LowShelf,
    HighShelf,
    Peaking,
    Gain,
    Pan,
    Delay,
    Compressor,
    Limiter,
    Gate,
    Reverb,
    ConvolutionReverb,
    Eq,
    Chorus,
    Flanger,
    Phaser,
    Tremolo,
    Distortion,
    Bitcrusher,
    PitchShift,
}

impl DspEffectKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::LowPass => "LowPass",
            Self::HighPass => "HighPass",
            Self::BandPass => "BandPass",
            Self::Notch => "Notch",
            Self::LowShelf => "LowShelf",
            Self::HighShelf => "HighShelf",
            Self::Peaking => "Peaking",
            Self::Gain => "Gain",
            Self::Pan => "Pan",
            Self::Delay => "Delay",
            Self::Compressor => "Compressor",
            Self::Limiter => "Limiter",
            Self::Gate => "Gate",
            Self::Reverb => "Reverb",
            Self::ConvolutionReverb => "ConvolutionReverb",
            Self::Eq => "Eq",
            Self::Chorus => "Chorus",
            Self::Flanger => "Flanger",
            Self::Phaser => "Phaser",
            Self::Tremolo => "Tremolo",
            Self::Distortion => "Distortion",
            Self::Bitcrusher => "Bitcrusher",
            Self::PitchShift => "PitchShift",
        }
    }
}

/// An in-place effect on interleaved audio. A constructor allocates every
/// buffer the effect will ever need; `process` runs on the audio thread, never
/// allocates, locks or does IO, and flushes NaN and infinite samples to zero
/// at its output.
pub trait DspEffect: Send + 'static {
    fn process(&mut self, buffer: &mut [f32], frames: usize, channels: usize, sample_rate: u32);
    fn reset(&mut self);
    /// Samples the effect keeps producing after its input goes silent.
    fn tail_samples(&self) -> usize;
    /// Clamps `value` into the table range; false for an index outside the
    /// table.
    fn set_param(&mut self, index: usize, value: f32) -> bool;
    fn param(&self, index: usize) -> Option<f32>;
    fn params(&self) -> &'static [DspParam];
    fn name(&self) -> &'static str;
    fn kind(&self) -> DspEffectKind;
}

pub(crate) fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub(crate) fn gain_to_db(gain: f32) -> f32 {
    20.0 * gain.max(1e-10).log10()
}

/// Whole frames in `ms` at `sample_rate`.
pub(crate) fn frames_for_ms(ms: f32, sample_rate: u32) -> usize {
    (ms * 1e-3 * sample_rate as f32).round() as usize
}

/// The one-pole coefficient whose step response settles to within 0.1% in
/// `time_ms`; zero, no smoothing, for a non-positive time.
pub(crate) fn smoothing_coefficient(time_ms: f32, sample_rate: u32) -> f32 {
    let samples = time_ms * 1e-3 * sample_rate as f32;
    if samples <= 0.0 {
        0.0
    } else {
        (-1000.0f32.ln() / samples).exp()
    }
}

/// The table defaults as a value array; entries past the table stay zero.
pub(crate) fn defaults<const N: usize>(params: &[DspParam]) -> [f32; N] {
    let mut values = [0.0; N];
    for (value, param) in values.iter_mut().zip(params) {
        *value = param.default;
    }
    values
}

/// `value` clamped to the table entry at `index`, or None outside the table.
/// A NaN falls back to the default so no effect ever computes from one.
pub(crate) fn clamp_param(params: &[DspParam], index: usize, value: f32) -> Option<f32> {
    let param = params.get(index)?;
    Some(if value.is_nan() {
        param.default
    } else {
        value.clamp(param.min, param.max)
    })
}

/// The interleaved samples a `process` call owns: the first `frames` frames of
/// `buffer`, clipped to what it holds, with non-finite input already flushed so
/// no effect's state is ever poisoned by one. None when there is nothing to
/// process.
pub(crate) fn input_samples(
    buffer: &mut [f32],
    frames: usize,
    channels: usize,
) -> Option<&mut [f32]> {
    if channels == 0 {
        return None;
    }
    let len = frames.min(buffer.len() / channels) * channels;
    if len == 0 {
        return None;
    }
    let samples = &mut buffer[..len];
    flush_non_finite(samples);
    Some(samples)
}

pub(crate) fn flush_non_finite(samples: &mut [f32]) {
    for sample in samples {
        if !sample.is_finite() {
            *sample = 0.0;
        }
    }
}

#[cfg(test)]
#[path = "../tests/dsp/mod.rs"]
mod tests;
