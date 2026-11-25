use crate::ffi::types::{FfiAudioEffectPreset, FfiAudioPreset, FfiAudioProcessorValue};
use acacia_audio_clock::SendTap;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use acacia_audio_effects::dsp::{MAX_DSP_DATA_BYTES, MAX_DSP_PARAMETERS};
use acacia_audio_effects::{dsp::DspEffectConfig, dsp::DspEffectKind, dsp::DspValue};
use acacia_audio_voice::{
    voice::preset::AudioPreset, voice::preset::EffectDefinition, voice::preset::EffectPreset,
    voice::routing::VoiceSend,
};
use acacia_scripting_core::abi;
use acacia_scripting_core::{FfiAudioModulator, FfiAudioVoiceSend};
use std::borrow::Cow;

/// Borrows one of a preset's nested arrays, refusing more than `max` values.
///
/// # Safety
///
/// When `count` is above zero, `data` is null or points to `count` readable
/// values that stay unchanged for `'a`.
unsafe fn slice<'a, T>(data: *const T, count: u32, max: u32) -> Result<&'a [T], AudioError> {
    if count > max {
        return Err(invalid("invalid preset array pointer or count"));
    }
    // SAFETY: the caller's contract covers `count` values at `data`.
    unsafe { abi::slice(data, count) }.map_err(|_| invalid("invalid preset array pointer or count"))
}

/// # Safety
///
/// The contract of [`slice`] for `count` bytes at `data`.
unsafe fn text<'a>(data: *const u8, count: u32, max: u32) -> Result<&'a str, AudioError> {
    // SAFETY: the caller's contract covers the text bytes.
    std::str::from_utf8(unsafe { slice(data, count, max)? })
        .map_err(|_| invalid("preset text must be UTF-8"))
}

/// # Safety
///
/// A data value's bytes satisfy the contract of [`slice`] for `'a`.
unsafe fn parameter(value: &FfiAudioProcessorValue) -> Result<DspValue<'_>, AudioError> {
    match value.kind {
        0 if value.float_value.is_finite() => Ok(DspValue::Float(value.float_value)),
        1 => Ok(DspValue::Integer(value.int_value)),
        2 if value.bool_value <= 1 => Ok(DspValue::Boolean(value.bool_value != 0)),
        3 => {
            // SAFETY: the caller's contract covers the nested data bytes.
            Ok(DspValue::Data(Cow::Borrowed(unsafe {
                slice(value.data, value.data_len, MAX_DSP_DATA_BYTES as u32)?
            })))
        }
        _ => Err(invalid("invalid preset parameter type or value")),
    }
}

/// Checks one effect and returns the bytes its copy retains.
///
/// # Safety
///
/// The effect's processor, impulse, parameter and data arrays satisfy the
/// contract of [`slice`].
unsafe fn validate_effect(effect: &FfiAudioEffectPreset) -> Result<usize, AudioError> {
    if effect.bypass > 1 {
        return Err(invalid("bypass must be 0 or 1"));
    }
    let kind = DspEffectKind::try_from(effect.kind)?;
    if effect.has_sidechain > 1
        || (effect.has_sidechain != 0 && kind != DspEffectKind::MultibandDynamics)
    {
        return Err(invalid("invalid preset external detector"));
    }
    // SAFETY: the caller's contract covers the processor name.
    let name = unsafe { text(effect.processor, effect.processor_length, 256)? };
    if kind == DspEffectKind::Custom {
        acacia_audio_effects::validate_processor_name(name)?;
    } else {
        if !name.is_empty() {
            return Err(invalid("only custom presets accept a processor name"));
        }
        DspEffectConfig::for_kind(kind)?;
    }
    // SAFETY: the caller's contract covers the impulse key.
    let impulse = unsafe { text(effect.impulse, effect.impulse_length, 4096)? };
    if !impulse.is_empty() && kind != DspEffectKind::ConvolutionReverb {
        return Err(invalid("only convolution effects accept an impulse key"));
    }
    // SAFETY: the caller's contract covers the parameter records.
    let parameters = unsafe {
        slice(
            effect.parameters,
            effect.parameter_count,
            MAX_DSP_PARAMETERS as u32,
        )?
    };
    let mut bytes =
        name.len() + impulse.len() + parameters.len() * size_of::<(usize, DspValue<'static>)>();
    for value in parameters {
        let index = value.index as usize;
        if index >= MAX_DSP_PARAMETERS {
            return Err(invalid("parameter index exceeds the supported range"));
        }
        // SAFETY: the caller's contract covers each data payload.
        let value = unsafe { parameter(&value.value)? };
        if kind != DspEffectKind::Custom {
            kind.params()
                .get(index)
                .ok_or_else(|| invalid("unknown preset parameter"))?
                .clamp(value.borrowed())?;
        }
        if let DspValue::Data(data) = value {
            bytes += data.len();
        }
    }
    Ok(bytes)
}

/// A managed preset whose arrays were checked before any world access, with
/// the byte count its copy retains.
pub struct PresetInput<'a> {
    effects: &'a [FfiAudioEffectPreset],
    sends: &'a [FfiAudioVoiceSend],
    modulators: &'a [FfiAudioModulator],
    bytes: usize,
}

impl<'a> PresetInput<'a> {
    test_access! {
        /// Checks every array and value the preset points to.
        ///
        /// # Safety
        ///
        /// The preset's effect, send and modulator arrays, and each effect's
        /// processor, impulse, parameter and data arrays, are null or point to
        /// readable storage for their declared counts that stays unchanged for `'a`.
        pub(crate) unsafe fn new(raw: &'a FfiAudioPreset) -> Result<Self, AudioError> {
            // SAFETY: the caller's contract covers the effect array.
            let effects = unsafe { slice(raw.effects, raw.effect_count, 8)? };
            // SAFETY: the caller's contract covers the send array.
            let sends = unsafe { slice(raw.sends, raw.send_count, 8)? };
            // SAFETY: the caller's contract covers the modulator array.
            let modulators = unsafe { slice(raw.modulators, raw.modulator_count, 8)? };
            let mut bytes = effects.len() * size_of::<EffectPreset>()
                + sends.len() * size_of::<VoiceSend>()
                + modulators.len() * size_of::<Option<acacia_audio_voice::voice::modulation::Modulator>>();
            for effect in effects {
                // SAFETY: the caller's contract covers each effect's nested arrays.
                bytes += unsafe { validate_effect(effect)? };
            }
            for send in sends {
                if send.pre_fader > 1 || !send.level.is_finite() || send.level < 0.0 {
                    return Err(invalid("invalid preset send"));
                }
            }
            for modulator in modulators {
                super::super::modulation::resolve(*modulator)
                    .map_err(|_| invalid("invalid preset modulator"))?;
            }
            Ok(Self {
                effects,
                sends,
                modulators,
                bytes,
            })
        }
    }

    test_access! {

        /// Reserves the copy's bytes from `memory`, then copies the preset. The
        /// result keeps no reference to the managed input.
        pub(crate) fn resolve(
            self,
            memory: &AudioMemory,
        ) -> Result<(AudioPreset, MemoryReservation), AudioError> {
            let storage = memory.reserve(AudioMemoryCategory::Dsp, self.bytes as u64)?;
            let mut preset = AudioPreset {
                effects: Vec::with_capacity(self.effects.len()),
                sends: Vec::with_capacity(self.sends.len()),
                modulators: Vec::with_capacity(self.modulators.len()),
            };
            for effect in self.effects {
                // SAFETY: `new`'s contract keeps every nested array readable and
                // unchanged for `'a`, and `new` validated each of them.
                preset.effects.push(unsafe { copy_effect(effect)? });
            }
            for send in self.sends {
                preset.sends.push(VoiceSend {
                    bus: acacia_audio_core::BusId(send.bus),
                    level: send.level,
                    tap: if send.pre_fader == 0 {
                        SendTap::PostFader
                    } else {
                        SendTap::PreFader
                    },
                });
            }
            for modulator in self.modulators {
                preset.modulators.push(
                    super::super::modulation::resolve(*modulator)
                        .map_err(|_| invalid("invalid preset modulator"))?,
                );
            }
            Ok((preset, storage))
        }
    }
}

/// Copies one validated effect.
///
/// # Safety
///
/// The contract of [`validate_effect`].
unsafe fn copy_effect(effect: &FfiAudioEffectPreset) -> Result<EffectPreset, AudioError> {
    let kind = DspEffectKind::try_from(effect.kind)?;
    let definition = if kind == DspEffectKind::Custom {
        EffectDefinition::Registered {
            // SAFETY: the caller's contract covers the processor name.
            processor: unsafe { text(effect.processor, effect.processor_length, 256)? }.into(),
        }
    } else {
        let mut config = DspEffectConfig::for_kind(kind)?;
        if let DspEffectConfig::MultibandDynamics { sidechain, .. } = &mut config {
            *sidechain =
                (effect.has_sidechain != 0).then_some(acacia_audio_core::BusId(effect.sidechain));
        }
        #[cfg(feature = "convolution")]
        if let DspEffectConfig::ConvolutionReverb { ir, .. } = &mut config {
            // SAFETY: the caller's contract covers the impulse key.
            *ir = unsafe { text(effect.impulse, effect.impulse_length, 4096)? }.into();
        }
        #[cfg(not(feature = "convolution"))]
        let _ = &mut config;
        EffectDefinition::BuiltIn(config)
    };
    // SAFETY: the caller's contract covers the parameter records.
    let raw_parameters = unsafe {
        slice(
            effect.parameters,
            effect.parameter_count,
            MAX_DSP_PARAMETERS as u32,
        )?
    };
    let mut parameters = Vec::with_capacity(raw_parameters.len());
    for value in raw_parameters {
        parameters.push((
            value.index as usize,
            // SAFETY: the caller's contract covers each data payload, which
            // is copied before this returns.
            unsafe { parameter(&value.value)? }.into_owned(),
        ));
    }
    Ok(EffectPreset {
        effect: definition,
        parameters,
        bypass: effect.bypass != 0,
    })
}
test_access! {

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio preset",
        reason,
    }
}
}

#[cfg(test)]
#[path = "../../tests/ffi_preset_resolution.rs"]
pub(crate) mod tests;
