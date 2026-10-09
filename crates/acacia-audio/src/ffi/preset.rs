use crate::{
    AudioError, AudioPreset, DspEffectConfig, DspEffectKind, EffectPreset, SendTap, VoiceId,
    VoiceSend,
};
use acacia_scripting_core::abi::{self, In};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiAudioEffectPreset, FfiAudioPreset, StatusCode};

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

/// Copies a managed preset and every array it points to.
///
/// # Safety
///
/// The preset's modulator, effect, parameter, impulse and send arrays are null or point
/// to readable storage for their declared counts for this call.
unsafe fn resolve(preset: &FfiAudioPreset) -> Result<AudioPreset, AudioError> {
    let mut resolved = AudioPreset::default();
    // SAFETY: the caller's contract covers the modulator array.
    for modulator in unsafe { slice(preset.modulators, preset.modulator_count, 8)? } {
        resolved.modulators.push(
            super::modulation::resolve(*modulator)
                .map_err(|_| invalid("invalid preset modulator"))?,
        );
    }
    // SAFETY: the caller's contract covers the effect array.
    for effect in unsafe { slice(preset.effects, preset.effect_count, 8)? } {
        if effect.bypass > 1 {
            return Err(invalid("bypass must be 0 or 1"));
        }
        let kind = DspEffectKind::try_from(effect.kind)?;
        let mut config = DspEffectConfig::for_kind(kind)?;
        // SAFETY: the caller's contract covers each effect's impulse bytes.
        unsafe { set_impulse(&mut config, effect)? };
        // SAFETY: the caller's contract covers each effect's parameter array.
        let parameters = unsafe { slice(effect.parameters, effect.parameter_count, 64)? }
            .iter()
            .map(|parameter| (parameter.index as usize, parameter.value))
            .collect();
        resolved.effects.push(EffectPreset {
            effect: config,
            parameters,
            bypass: effect.bypass != 0,
        });
    }
    // SAFETY: the caller's contract covers the send array.
    for send in unsafe { slice(preset.sends, preset.send_count, 8)? } {
        let tap = match send.pre_fader {
            0 => SendTap::PostFader,
            1 => SendTap::PreFader,
            _ => return Err(invalid("send tap must be 0 or 1")),
        };
        resolved.sends.push(VoiceSend {
            bus: crate::BusId(send.bus),
            level: send.level,
            tap,
        });
    }
    Ok(resolved)
}

/// Reads the preset a play call passed beside its options, if any.
///
/// # Safety
///
/// The contract of [`resolve`] when `preset` is not null.
pub(super) unsafe fn optional(
    preset: In<'_, FfiAudioPreset>,
) -> Result<Option<AudioPreset>, StatusCode> {
    let Some(preset) = preset else {
        return Ok(None);
    };
    // SAFETY: the caller upholds the contract of `resolve`.
    unsafe { resolve(preset) }
        .map(Some)
        .map_err(super::status_from_audio_error)
}

/// # Safety
///
/// The impulse bytes are null or point to `impulse_length` readable bytes.
unsafe fn set_impulse(
    config: &mut DspEffectConfig,
    preset: &FfiAudioEffectPreset,
) -> Result<(), AudioError> {
    if preset.impulse_length == 0 {
        return Ok(());
    }
    // SAFETY: the caller's contract covers the impulse bytes.
    let bytes = unsafe { slice(preset.impulse, preset.impulse_length, 4096)? };
    let key = std::str::from_utf8(bytes).map_err(|_| invalid("impulse key must be UTF-8"))?;
    #[cfg(feature = "convolution")]
    if let DspEffectConfig::ConvolutionReverb { ir, .. } = config {
        *ir = key.into();
        return Ok(());
    }
    let _ = (config, key);
    Err(invalid("only convolution effects accept an impulse key"))
}

fn invalid(reason: &'static str) -> AudioError {
    AudioError::InvalidParameter {
        name: "audio preset",
        reason,
    }
}

/// Replace a voice's effects and sends with one preset.
///
/// # Safety
///
/// The preset's nested arrays are null or point to readable storage for their
/// declared counts, which stays valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_apply_preset(
    voice: u32,
    preset: In<'_, FfiAudioPreset>,
) -> StatusCode {
    let preset = match abi::required(preset) {
        Ok(preset) => preset,
        Err(err) => return report("preset", err),
    };
    // SAFETY: the caller passes the preset's arrays as this export's contract
    // states.
    let preset = match unsafe { resolve(preset) } {
        Ok(preset) => preset,
        Err(error) => return super::status_from_audio_error(error),
    };
    super::voice::with_audio_state_mut(|state| state.apply_preset(VoiceId(voice), &preset))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_preset_load_state(voice: u32) -> i32 {
    load_code(crate::EffectTarget::Voice(VoiceId(voice)))
}

fn load_code(target: crate::EffectTarget) -> i32 {
    use crate::mixer::control::EffectLoadState;
    read_load(target, |state| match state {
        EffectLoadState::Ready => 0,
        EffectLoadState::NeedsImpulse => 1,
        EffectLoadState::Loading => 2,
        EffectLoadState::Failed(_) => 3,
    })
    .unwrap_or(-1)
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_get_preset_error(
    voice: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes, as this export's contract states.
    unsafe { load_error(crate::EffectTarget::Voice(VoiceId(voice)), out, capacity) }
}

/// Copies the target's preset load error into `out`.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
unsafe fn load_error(target: crate::EffectTarget, out: *mut u8, capacity: i32) -> i32 {
    read_load(target, |state| {
        let message = match state {
            crate::mixer::control::EffectLoadState::Failed(message) => message.as_ref(),
            _ => "",
        };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        super::value::copy_text(message, out)
    })
    .unwrap_or(-1)
}

fn read_load<T>(
    target: crate::EffectTarget,
    read: impl FnOnce(&crate::mixer::control::EffectLoadState) -> T,
) -> Option<T> {
    use acacia_scripting_core::ffi::access::read_resource_optional;
    let value = match target {
        crate::EffectTarget::Voice(voice) => {
            read_resource_optional::<crate::AudioState, _>(|audio| {
                audio.preset_load_state(voice).map(read)
            })
        }
        crate::EffectTarget::Bus(bus) => read_resource_optional::<crate::AudioMixer, _>(|mixer| {
            mixer.preset_load_state(bus).map(read)
        }),
    }
    .flatten()
    .flatten();
    if value.is_none() {
        acacia_scripting_core::error_buffer::set_last_error("audio preset state is unavailable");
    }
    value
}

/// Replace a bus's effects and sends with one preset.
///
/// # Safety
///
/// The preset's nested arrays are null or point to readable storage for their
/// declared counts, which stays valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bus_apply_preset(
    bus: u32,
    preset: In<'_, FfiAudioPreset>,
) -> StatusCode {
    let preset = match abi::required(preset) {
        Ok(preset) => preset,
        Err(err) => return report("preset", err),
    };
    // SAFETY: the caller passes the preset's arrays as this export's contract
    // states.
    let preset = match unsafe { resolve(preset) } {
        Ok(preset) => preset,
        Err(error) => return super::status_from_audio_error(error),
    };
    super::mixer::mutate(|mixer| mixer.apply_preset(crate::BusId(bus), &preset))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bus_get_preset_load_state(bus: u32) -> i32 {
    load_code(crate::EffectTarget::Bus(crate::BusId(bus)))
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_bus_get_preset_error(
    bus: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    // SAFETY: the caller passes `out` as null or writable for `capacity`
    // bytes, as this export's contract states.
    unsafe { load_error(crate::EffectTarget::Bus(crate::BusId(bus)), out, capacity) }
}
