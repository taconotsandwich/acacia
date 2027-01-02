//! What the other audio crates need of the effect types. Games cannot name this
//! module.

use std::borrow::Cow;

use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;

use crate::effects::parameter::invalid;
use crate::effects::*;

/// The parameters of a built-in effect, in index order.
pub const fn effect_params(kind: AudioEffectKind) -> &'static [AudioEffectParameterInfo] {
    match kind {
        AudioEffectKind::LowPass => LowPass::PARAMS,
        AudioEffectKind::HighPass => HighPass::PARAMS,
        AudioEffectKind::BandPass => BandPass::PARAMS,
        AudioEffectKind::Notch => Notch::PARAMS,
        AudioEffectKind::LowShelf => LowShelf::PARAMS,
        AudioEffectKind::HighShelf => HighShelf::PARAMS,
        AudioEffectKind::Peaking => Peaking::PARAMS,
        AudioEffectKind::Gain => Gain::PARAMS,
        AudioEffectKind::Pan => Pan::PARAMS,
        AudioEffectKind::Delay => Delay::PARAMS,
        AudioEffectKind::Compressor => Compressor::PARAMS,
        AudioEffectKind::Limiter => Limiter::PARAMS,
        AudioEffectKind::Gate => Gate::PARAMS,
        AudioEffectKind::Reverb => Reverb::PARAMS,
        #[cfg(feature = "convolution")]
        AudioEffectKind::ConvolutionReverb => ConvolutionReverb::PARAMS,
        #[cfg(not(feature = "convolution"))]
        AudioEffectKind::ConvolutionReverb => &[],
        AudioEffectKind::Eq => Eq::PARAMS,
        AudioEffectKind::Chorus => Chorus::PARAMS,
        AudioEffectKind::Flanger => Flanger::PARAMS,
        AudioEffectKind::Phaser => Phaser::PARAMS,
        AudioEffectKind::Tremolo => Tremolo::PARAMS,
        AudioEffectKind::Distortion => Distortion::PARAMS,
        AudioEffectKind::Bitcrusher => Bitcrusher::PARAMS,
        AudioEffectKind::PitchShift => PitchShift::PARAMS,
        AudioEffectKind::Normalize => Normalize::PARAMS,
        AudioEffectKind::Custom => &[],
        AudioEffectKind::MultibandDynamics => MultibandDynamics::PARAMS,
        AudioEffectKind::Harmonizer => Harmonizer::PARAMS,
    }
}

/// The parameter at `index` in the table of an effect of `kind`.
pub const fn effect_parameter(kind: AudioEffectKind, index: usize) -> AudioEffectParameterId {
    AudioEffectParameterId::at(
        kind,
        if index > u16::MAX as usize {
            u16::MAX
        } else {
            index as u16
        },
    )
}

/// The authored name of an effect kind.
pub const fn effect_name(kind: AudioEffectKind) -> &'static str {
    match kind {
        AudioEffectKind::LowPass => "LowPass",
        AudioEffectKind::HighPass => "HighPass",
        AudioEffectKind::BandPass => "BandPass",
        AudioEffectKind::Notch => "Notch",
        AudioEffectKind::LowShelf => "LowShelf",
        AudioEffectKind::HighShelf => "HighShelf",
        AudioEffectKind::Peaking => "Peaking",
        AudioEffectKind::Gain => "Gain",
        AudioEffectKind::Pan => "Pan",
        AudioEffectKind::Delay => "Delay",
        AudioEffectKind::Compressor => "Compressor",
        AudioEffectKind::Limiter => "Limiter",
        AudioEffectKind::Gate => "Gate",
        AudioEffectKind::Reverb => "Reverb",
        AudioEffectKind::ConvolutionReverb => "ConvolutionReverb",
        AudioEffectKind::Eq => "Eq",
        AudioEffectKind::Chorus => "Chorus",
        AudioEffectKind::Flanger => "Flanger",
        AudioEffectKind::Phaser => "Phaser",
        AudioEffectKind::Tremolo => "Tremolo",
        AudioEffectKind::Distortion => "Distortion",
        AudioEffectKind::Bitcrusher => "Bitcrusher",
        AudioEffectKind::PitchShift => "PitchShift",
        AudioEffectKind::Normalize => "Normalize",
        AudioEffectKind::Custom => "Custom",
        AudioEffectKind::MultibandDynamics => "MultibandDynamics",
        AudioEffectKind::Harmonizer => "Harmonizer",
    }
}

pub fn float_value(value: &AudioEffectParameterValue<'_>) -> Option<f32> {
    match value {
        AudioEffectParameterValue::Float(value) => Some(*value),
        _ => None,
    }
}

/// The same value without its own copy of the data.
pub fn borrowed_value<'a>(value: &'a AudioEffectParameterValue<'_>) -> AudioEffectParameterValue<'a> {
    match value {
        AudioEffectParameterValue::Float(value) => AudioEffectParameterValue::Float(*value),
        AudioEffectParameterValue::Integer(value) => AudioEffectParameterValue::Integer(*value),
        AudioEffectParameterValue::Boolean(value) => AudioEffectParameterValue::Boolean(*value),
        AudioEffectParameterValue::Data(value) => AudioEffectParameterValue::Data(Cow::Borrowed(value)),
    }
}

pub const fn integer_parameter(name: &'static str, min: i32, max: i32, default: i32) -> AudioEffectParameterInfo {
    AudioEffectParameterInfo {
        name: Cow::Borrowed(name),
        shape: AudioEffectParameterShape::Integer { min, max, default },
    }
}

pub const fn boolean_parameter(name: &'static str, default: bool) -> AudioEffectParameterInfo {
    AudioEffectParameterInfo {
        name: Cow::Borrowed(name),
        shape: AudioEffectParameterShape::Boolean { default },
    }
}

pub const fn data_parameter(name: &'static str, max_bytes: usize, default: &'static [u8]) -> AudioEffectParameterInfo {
    AudioEffectParameterInfo {
        name: Cow::Borrowed(name),
        shape: AudioEffectParameterShape::Data {
            max_bytes,
            default: Cow::Borrowed(default),
        },
    }
}

/// The minimum, maximum and default of a float parameter.
pub fn float_bounds(parameter: &AudioEffectParameterInfo) -> Option<(f32, f32, f32)> {
    match parameter.shape {
        AudioEffectParameterShape::Float { min, max, default } => Some((min, max, default)),
        _ => None,
    }
}

pub fn default_value(parameter: &AudioEffectParameterInfo) -> AudioEffectParameterValue<'_> {
    match &parameter.shape {
        AudioEffectParameterShape::Float { default, .. } => AudioEffectParameterValue::Float(*default),
        AudioEffectParameterShape::Integer { default, .. } => AudioEffectParameterValue::Integer(*default),
        AudioEffectParameterShape::Boolean { default } => AudioEffectParameterValue::Boolean(*default),
        AudioEffectParameterShape::Data { default, .. } => AudioEffectParameterValue::Data(Cow::Borrowed(default)),
    }
}

/// Reject mismatched types and non-finite values; clamp numeric values to
/// the descriptor bounds. Data is borrowed or moved without copying here.
pub fn clamp_value<'a>(
    parameter: &AudioEffectParameterInfo,
    value: AudioEffectParameterValue<'a>,
) -> Result<AudioEffectParameterValue<'a>, AudioError> {
    parameter.validate()?;
    match (&parameter.shape, value) {
        (AudioEffectParameterShape::Float { min, max, .. }, AudioEffectParameterValue::Float(value))
            if value.is_finite() =>
        {
            Ok(AudioEffectParameterValue::Float(value.clamp(*min, *max)))
        }
        (AudioEffectParameterShape::Integer { min, max, .. }, AudioEffectParameterValue::Integer(value)) => {
            Ok(AudioEffectParameterValue::Integer(value.clamp(*min, *max)))
        }
        (AudioEffectParameterShape::Boolean { .. }, AudioEffectParameterValue::Boolean(value)) => {
            Ok(AudioEffectParameterValue::Boolean(value))
        }
        (AudioEffectParameterShape::Data { max_bytes, .. }, AudioEffectParameterValue::Data(value))
            if value.len() <= *max_bytes =>
        {
            Ok(AudioEffectParameterValue::Data(value))
        }
        _ => Err(invalid("parameter type mismatch, non-finite value, or oversized data")),
    }
}
