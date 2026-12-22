//! Bus effects: the allocation-free processing trait every effect implements,
//! the parameter tables the mixer, the config and the managed bindings share,
//! and the helpers the effects build on.

pub mod biquad;
pub mod bitcrusher;
pub mod config;
#[cfg(feature = "convolution")]
pub mod convolution;
pub mod delay;
pub mod distortion;
pub mod dynamics;
pub mod eq;
pub mod gain_pan;
pub mod harmonizer;
#[cfg(feature = "convolution")]
pub mod impulse_response;
pub mod modulated_delay;
pub mod multiband;
pub mod normalize;
mod owned;
pub mod phaser;
pub mod pitch_shift;
pub mod reverb;
pub(crate) mod sidechain;
pub mod snapshot;
pub use sidechain::AudioEffectSidechain;
mod tail;
pub mod tremolo;
pub use tail::AudioEffectParameterRange;

pub use biquad::{BandPass, HighPass, HighShelf, LowPass, LowShelf, Notch, Peaking};
pub use bitcrusher::Bitcrusher;
pub use config::AudioEffectConfig;
#[cfg(feature = "convolution")]
pub use convolution::ConvolutionReverb;
pub use delay::Delay;
pub use distortion::Distortion;
pub use dynamics::{Compressor, Gate, Limiter};
pub use eq::Eq;
pub use gain_pan::{Gain, Pan};
pub use harmonizer::Harmonizer;
pub use modulated_delay::{Chorus, Flanger};
pub use multiband::{DynamicsBandConfig, MultibandDynamics};
pub use normalize::Normalize;
pub use phaser::Phaser;
pub use pitch_shift::PitchShift;
pub use reverb::Reverb;
pub use snapshot::AudioProcessorSnapshotError;
pub use tremolo::Tremolo;

/// The most channels an effect keeps per-channel state for. Channels beyond
/// it pass through untouched.
pub const MAX_CHANNELS: usize = acacia_audio_core::MAX_AUDIO_CHANNELS;

pub mod parameter;
pub mod params;
pub use parameter::{
    AudioEffectParameterInfo, AudioEffectParameterShape, AudioEffectParameterValue, MAX_AUDIO_EFFECT_DATA_BYTES,
    MAX_AUDIO_EFFECT_PARAMETERS, PreparedAudioEffectParameterValue,
};

/// Every effect the audio stack has or will have; the config tag and the
/// managed `AudioEffectKind` enum mirror it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum AudioEffectKind {
    LowPass = 0,
    HighPass = 1,
    BandPass = 2,
    Notch = 3,
    LowShelf = 4,
    HighShelf = 5,
    Peaking = 6,
    Gain = 7,
    Pan = 8,
    Delay = 9,
    Compressor = 10,
    Limiter = 11,
    Gate = 12,
    Reverb = 13,
    ConvolutionReverb = 14,
    Eq = 15,
    Chorus = 16,
    Flanger = 17,
    Phaser = 18,
    Tremolo = 19,
    Distortion = 20,
    Bitcrusher = 21,
    PitchShift = 22,
    Normalize = 23,
    /// An effect a Rust script inserts through
    /// `AudioMixer::add_custom_effect`: it has no config, and its parameters
    /// are the table the effect itself reports.
    Custom = 24,
    MultibandDynamics = 25,
    Harmonizer = 26,
}

impl AudioEffectKind {
    pub const ALL: [Self; 27] = [
        Self::LowPass,
        Self::HighPass,
        Self::BandPass,
        Self::Notch,
        Self::LowShelf,
        Self::HighShelf,
        Self::Peaking,
        Self::Gain,
        Self::Pan,
        Self::Delay,
        Self::Compressor,
        Self::Limiter,
        Self::Gate,
        Self::Reverb,
        Self::ConvolutionReverb,
        Self::Eq,
        Self::Chorus,
        Self::Flanger,
        Self::Phaser,
        Self::Tremolo,
        Self::Distortion,
        Self::Bitcrusher,
        Self::PitchShift,
        Self::Normalize,
        Self::Custom,
        Self::MultibandDynamics,
        Self::Harmonizer,
    ];

    #[doc(hidden)]
    pub const fn params(self) -> &'static [AudioEffectParameterInfo] {
        match self {
            Self::LowPass => LowPass::PARAMS,
            Self::HighPass => HighPass::PARAMS,
            Self::BandPass => BandPass::PARAMS,
            Self::Notch => Notch::PARAMS,
            Self::LowShelf => LowShelf::PARAMS,
            Self::HighShelf => HighShelf::PARAMS,
            Self::Peaking => Peaking::PARAMS,
            Self::Gain => Gain::PARAMS,
            Self::Pan => Pan::PARAMS,
            Self::Delay => Delay::PARAMS,
            Self::Compressor => Compressor::PARAMS,
            Self::Limiter => Limiter::PARAMS,
            Self::Gate => Gate::PARAMS,
            Self::Reverb => Reverb::PARAMS,
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb => ConvolutionReverb::PARAMS,
            #[cfg(not(feature = "convolution"))]
            Self::ConvolutionReverb => &[],
            Self::Eq => Eq::PARAMS,
            Self::Chorus => Chorus::PARAMS,
            Self::Flanger => Flanger::PARAMS,
            Self::Phaser => Phaser::PARAMS,
            Self::Tremolo => Tremolo::PARAMS,
            Self::Distortion => Distortion::PARAMS,
            Self::Bitcrusher => Bitcrusher::PARAMS,
            Self::PitchShift => PitchShift::PARAMS,
            Self::Normalize => Normalize::PARAMS,
            Self::Custom => &[],
            Self::MultibandDynamics => MultibandDynamics::PARAMS,
            Self::Harmonizer => Harmonizer::PARAMS,
        }
    }

    #[doc(hidden)]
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
            Self::Normalize => "Normalize",
            Self::Custom => "Custom",
            Self::MultibandDynamics => "MultibandDynamics",
            Self::Harmonizer => "Harmonizer",
        }
    }
}

impl TryFrom<u8> for AudioEffectKind {
    type Error = acacia_audio_core::AudioError;
    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::ALL
            .get(usize::from(value))
            .copied()
            .ok_or(acacia_audio_core::AudioError::InvalidParameter {
                name: "effect kind",
                reason: "unknown effect type",
            })
    }
}

/// An in-place effect on interleaved audio. A constructor allocates every
/// buffer the effect will ever need; `process` runs on the audio thread, never
/// allocates, locks or does IO, and flushes NaN and infinite samples to zero
/// at its output.
pub trait AudioEffectProcessor: Send + 'static {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        sample_rate: u32,
        sidechain: Option<AudioEffectSidechain<'_>>,
    );
    /// Optional bus used as the external detector. The mixer supplies its
    /// delayed PCM to `process`; processors must reserve the program delay
    /// during preparation and include it in `latency_frames`.
    fn sidechain(&self) -> Option<acacia_audio_core::AudioBusId> {
        None
    }
    /// Configure a prepared external detector without allocation. Unsupported
    /// processors reject the route and leave their state unchanged.
    fn set_sidechain(&mut self, _key: Option<acacia_audio_core::AudioBusId>) -> bool {
        false
    }
    fn reset(&mut self);
    /// Size of the current processor snapshot, without allocating or changing state.
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        Err(AudioProcessorSnapshotError::Unsupported)
    }
    /// Write the complete processor state without allocating or changing it.
    /// On the render thread the supplied writer, including `flush`, must be
    /// nonblocking and allocation-free. A short buffer returns an error.
    fn write_snapshot(&self, _output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        Err(AudioProcessorSnapshotError::Unsupported)
    }
    /// Restore on the control thread. Validate before changing the processor;
    /// the destination must have the same preparation and buffer capacities.
    fn restore_snapshot(&mut self, _input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        Err(AudioProcessorSnapshotError::Unsupported)
    }
    /// Samples the effect keeps producing after its input goes silent.
    fn tail_samples(&self) -> usize;
    /// Conservative tail over the current values and the supplied parameter
    /// ranges, without changing processor state. Effects whose tail depends
    /// on a modulated parameter must override this method.
    fn tail_samples_with_params(&self, _ranges: &[AudioEffectParameterRange]) -> usize {
        self.tail_samples()
    }
    /// Processing delay in output frames, excluding intentional echoes and
    /// reverberation. A zero-latency effect can use the default.
    fn latency_frames(&self) -> usize {
        0
    }
    /// Clamp numeric values to their descriptor bounds. Return false for an
    /// unknown index, a type mismatch or data beyond the declared capacity.
    /// Data is borrowed for this call only; copy it into preallocated storage.
    fn set_param(&mut self, index: usize, value: AudioEffectParameterValue<'_>) -> bool;
    /// Return the current value without allocating. Data borrows processor storage.
    fn param(&self, index: usize) -> Option<AudioEffectParameterValue<'_>>;
    /// Descriptors remain unchanged for the processor's lifetime.
    fn params(&self) -> &[AudioEffectParameterInfo];
    fn name(&self) -> &str;
    fn kind(&self) -> AudioEffectKind;
}

pub(crate) fn db_to_gain(db: f32) -> f32 {
    acacia_audio_core::units::db_to_linear(db)
}

pub fn gain_to_db(gain: f32) -> f32 {
    acacia_audio_core::units::linear_to_db(gain)
}

/// Whole frames in `ms` at `sample_rate`.
pub(crate) fn frames_for_ms(ms: f32, sample_rate: u32) -> usize {
    (ms * 1e-3 * sample_rate as f32).round() as usize
}

/// The one-pole coefficient whose step response settles to within 0.1% in
/// `time_ms`; zero, no smoothing, for a non-positive time.
pub fn smoothing_coefficient(time_ms: f32, sample_rate: u32) -> f32 {
    let samples = time_ms * 1e-3 * sample_rate as f32;
    if samples <= 0.0 {
        0.0
    } else {
        (-1000.0f32.ln() / samples).exp()
    }
}

/// The table defaults as a value array; entries past the table stay zero.
pub(crate) fn defaults<const N: usize>(params: &[AudioEffectParameterInfo]) -> [f32; N] {
    let mut values = [0.0; N];
    for (value, param) in values.iter_mut().zip(params) {
        *value = param.default_value().float().expect("built-in float parameter");
    }
    values
}

/// `value` clamped to the table entry at `index`, or None outside the table.
/// A NaN falls back to the default so no effect ever computes from one.
pub fn clamp_param(
    params: &[AudioEffectParameterInfo],
    index: usize,
    value: AudioEffectParameterValue<'_>,
) -> Option<f32> {
    let (min, max, default) = params.get(index)?.float_bounds()?;
    let value = value.float()?;
    Some(if value.is_nan() { default } else { value.clamp(min, max) })
}

/// The interleaved samples a `process` call owns: the first `frames` frames of
/// `buffer`, clipped to what it holds, with non-finite input already flushed so
/// no effect's state is ever poisoned by one. None when there is nothing to
/// process.
pub(crate) fn input_samples(buffer: &mut [f32], frames: usize, channels: usize) -> Option<&mut [f32]> {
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

pub fn flush_non_finite(samples: &mut [f32]) {
    for sample in samples {
        if !sample.is_finite() {
            *sample = 0.0;
        }
    }
}

#[cfg(test)]
#[path = "../tests/effects/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/effects/history_memory.rs"]
mod history_memory;

impl std::fmt::Debug for dyn AudioEffectProcessor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}
