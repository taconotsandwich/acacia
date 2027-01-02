use super::{AudioEffect, missing_effect, value};
use crate::conversions::FromFfi;
use crate::ffi_types::FfiAudioEffectHandle;
use crate::ffi_types::FfiAudioEffectParameterInfo;
use acacia_audio_effects::{AudioEffectParameterId, AudioEffectParameterIdInternal as _};
use acacia_audio_effects::{effects::AudioEffectParameterShape, effects::AudioEffectParameterValue};
use acacia_audio_mixer_control::control::EffectControl;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ffi_abi::{self as abi, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

pub(super) fn invalid_parameter() -> acacia_audio_core::AudioError {
    acacia_audio_core::AudioError::InvalidParameter {
        name: "effect parameter",
        reason: "unknown parameter or parameter type mismatch",
    }
}

/// The value of the parameter at `index` of an effect of `kind`.
#[cfg(test)]
pub(crate) fn param(kind: acacia_audio_effects::effects::AudioEffectKind, index: usize) -> u32 {
    acacia_audio_effects::engine::effect_parameter(kind, index).code()
}

/// The place of the parameter `code` names, refused on another kind of effect.
pub(super) fn index(control: Option<&EffectControl>, code: u32) -> Result<usize, acacia_audio_core::AudioError> {
    AudioEffectParameterId::from_code(code)?.index_on(control.ok_or_else(missing_effect)?.kind)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_param_count(effect: FfiAudioEffectHandle) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_effect!(effect, read, |owner| {
            owner
                .effect(AudioEffect::from_ffi(effect)?)
                .map(|effect| effect.parameters.len() as i32)
                .ok_or_else(missing_effect)
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_param_info(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    out: Out<'_, FfiAudioEffectParameterInfo>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = with_effect!(effect, read, |owner| {
            let control = owner.effect(AudioEffect::from_ffi(effect)?);
            let index = index(control, parameter)?;
            let parameter = control
                .and_then(|control| control.parameters.get(index))
                .ok_or_else(invalid_parameter)?;
            Ok(encode_parameter(parameter))
        });
        value::write(out, result)
    })
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_effect_get_param_name(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        with_effect!(effect, read, |owner| {
            let control = owner.effect(AudioEffect::from_ffi(effect)?);
            let index = index(control, parameter)?;
            let parameter = control
                .and_then(|control| control.parameters.get(index))
                .ok_or_else(invalid_parameter)?;
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(&parameter.name, out))
        })
        .unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_param_int(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    value: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_effect!(effect, mutate, |owner| {
            let handle = AudioEffect::from_ffi(effect)?;
            let index = index(owner.effect(handle), parameter)?;
            owner.set_effect_param(handle, index, value)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_param_int(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = with_effect!(effect, read, |owner| {
            let handle = AudioEffect::from_ffi(effect)?;
            let index = index(owner.effect(handle), parameter)?;
            match owner.effect_param(handle, index) {
                Some(AudioEffectParameterValue::Integer(value)) => Ok(value),
                _ => Err(invalid_parameter()),
            }
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_set_param_bool(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    value: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if value > 1 {
            return value::invalid("parameter boolean must be 0 or 1");
        }
        with_effect!(effect, mutate, |owner| {
            let handle = AudioEffect::from_ffi(effect)?;
            let index = index(owner.effect(handle), parameter)?;
            owner.set_effect_param(handle, index, value != 0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_effect_get_param_bool(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = with_effect!(effect, read, |owner| {
            let handle = AudioEffect::from_ffi(effect)?;
            let index = index(owner.effect(handle), parameter)?;
            match owner.effect_param(handle, index) {
                Some(AudioEffectParameterValue::Boolean(value)) => Ok(u8::from(value)),
                _ => Err(invalid_parameter()),
            }
        });
        value::write(out, result)
    })
}

/// # Safety
/// `data` must be readable for `len` bytes, or null when `len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_effect_set_param_data(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    data: *const u8,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if usize::try_from(len).is_ok_and(|len| len > acacia_audio_effects::effects::MAX_AUDIO_EFFECT_DATA_BYTES) {
            return value::invalid("invalid effect parameter data buffer");
        }
        // SAFETY: the caller passes `data` readable for `len` bytes, as this
        // export's contract states.
        let data = match unsafe { abi::slice(data, len) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        with_effect!(effect, mutate, |owner| {
            let handle = AudioEffect::from_ffi(effect)?;
            let index = index(owner.effect(handle), parameter)?;
            owner.set_effect_param(handle, index, data)
        })
    })
}

/// Returns the required length. An undersized destination is left untouched.
/// Set `default_value` to 1 to read the descriptor default instead of the live value.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_effect_get_param_data(
    effect: FfiAudioEffectHandle,
    parameter: u32,
    default_value: u8,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        if default_value > 1 {
            value::invalid("invalid effect parameter data read options");
            return -1;
        }
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = match unsafe { abi::query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        with_effect!(effect, read, |owner| {
            let control = owner
                .effect(AudioEffect::from_ffi(effect)?)
                .ok_or_else(missing_effect)?;
            let index = index(Some(control), parameter)?;
            let parameter = control.parameters.get(index).ok_or_else(invalid_parameter)?;
            let data = if default_value != 0 {
                acacia_audio_effects::engine::default_value(parameter)
            } else {
                control.values[index].borrowed()
            };
            let AudioEffectParameterValue::Data(data) = data else {
                return Err(invalid_parameter());
            };
            Ok(abi::copy_exact(out, &data).required as i32)
        })
        .unwrap_or(-1)
    })
}

pub fn encode_parameter(
    parameter: &acacia_audio_effects::effects::AudioEffectParameterInfo,
) -> FfiAudioEffectParameterInfo {
    let mut info = FfiAudioEffectParameterInfo {
        shape: 0,
        float_min: 0.0,
        float_max: 0.0,
        float_default: 0.0,
        int_min: 0,
        int_max: 0,
        int_default: 0,
        data_max_bytes: 0,
        bool_default: 0,
    };
    match &parameter.shape {
        AudioEffectParameterShape::Float { min, max, default } => {
            info.shape = 0;
            info.float_min = *min;
            info.float_max = *max;
            info.float_default = *default;
        }
        AudioEffectParameterShape::Integer { min, max, default } => {
            info.shape = 1;
            info.int_min = *min;
            info.int_max = *max;
            info.int_default = *default;
        }
        AudioEffectParameterShape::Boolean { default } => {
            info.shape = 2;
            info.bool_default = u8::from(*default);
        }
        AudioEffectParameterShape::Data { max_bytes, .. } => {
            info.shape = 3;
            info.data_max_bytes = *max_bytes as u32;
        }
        _ => {}
    }
    info
}
