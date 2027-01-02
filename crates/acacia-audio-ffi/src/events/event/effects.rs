use crate::ffi_types::FfiAudioEffectParameterInfo;
use crate::value;
use acacia_audio_core::AudioEventId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::AudioEffectParameterIdInternal as _;
use acacia_audio_effects::effects::{AudioEffectParameterId, AudioEffectParameterValue};
use acacia_audio_event::AudioEvents;
use acacia_ffi_abi::{self as abi, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::report;

/// The place of the parameter `code` names, refused on another kind of effect.
fn index(events: &AudioEvents, event: u32, slot: u32, code: u32) -> Result<usize, acacia_audio_core::AudioError> {
    AudioEffectParameterId::from_code(code)?.index_on(events.effect_kind(AudioEventId::from_raw(event), slot as usize)?)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_count(event: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| events.effect_count(AudioEventId::from_raw(event))).map_or(-1, |count| count as i32)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_kind(event: u32, slot: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| events.effect_kind(AudioEventId::from_raw(event), slot as usize))
            .map_or(-1, |kind| kind as i32)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_param(event: u32, slot: u32, parameter: u32) -> f32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| {
            acacia_audio_effects::engine::float_value(&events.effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
            )?)
            .ok_or(acacia_audio_core::AudioError::InvalidParameter {
                name: "event effect",
                reason: "parameter is not a float",
            })
        })
        .unwrap_or(f32::NAN)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_effect_param(event: u32, slot: u32, parameter: u32, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::mutate(|events| {
            events.set_effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
                value,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_bypass(event: u32, slot: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| events.effect_bypass(AudioEventId::from_raw(event), slot as usize)).map_or(255, u8::from)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_effect_bypass(event: u32, slot: u32, bypass: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if bypass > 1 {
            return value::invalid("bypass must be 0 or 1");
        }
        super::mutate(|events| events.set_effect_bypass(AudioEventId::from_raw(event), slot as usize, bypass != 0))
    })
}

fn invalid_parameter() -> acacia_audio_core::AudioError {
    acacia_audio_core::AudioError::InvalidParameter {
        name: "event effect",
        reason: "unknown parameter or parameter type mismatch",
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_param_count(event: u32, slot: u32) -> i32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| events.effect_param_count(AudioEventId::from_raw(event), slot as usize))
            .map_or(-1, |count| count as i32)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_param_info(
    event: u32,
    slot: u32,
    parameter: u32,
    out: Out<'_, FfiAudioEffectParameterInfo>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = super::read(|events| {
            events
                .effect_param_info(
                    AudioEventId::from_raw(event),
                    slot as usize,
                    index(events, event, slot, parameter)?,
                )
                .map(crate::device::effects::encode_parameter)
        });
        value::write(out, result)
    })
}

/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_effect_param_name(
    event: u32,
    slot: u32,
    parameter: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        super::read(|events| {
            let parameter = events.effect_param_info(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
            )?;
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
pub extern "C" fn acacia_audio_event_set_effect_param_int(
    event: u32,
    slot: u32,
    parameter: u32,
    value: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::mutate(|events| {
            events.set_effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
                value,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_param_int(
    event: u32,
    slot: u32,
    parameter: u32,
    out: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = super::read(|events| {
            match events.effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
            )? {
                AudioEffectParameterValue::Integer(value) => Ok(value),
                _ => Err(invalid_parameter()),
            }
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_set_effect_param_bool(
    event: u32,
    slot: u32,
    parameter: u32,
    value: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if value > 1 {
            return value::invalid("parameter boolean must be 0 or 1");
        }
        super::mutate(|events| {
            events.set_effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
                value != 0,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_event_get_effect_param_bool(
    event: u32,
    slot: u32,
    parameter: u32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = super::read(|events| {
            match events.effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
            )? {
                AudioEffectParameterValue::Boolean(value) => Ok(u8::from(value)),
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
pub unsafe extern "C" fn acacia_audio_event_set_effect_param_data(
    event: u32,
    slot: u32,
    parameter: u32,
    data: *const u8,
    len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if usize::try_from(len).is_ok_and(|len| len > acacia_audio_effects::effects::MAX_AUDIO_EFFECT_DATA_BYTES) {
            return value::invalid("invalid event parameter data buffer");
        }
        // SAFETY: the caller passes `data` readable for `len` bytes, as this
        // export's contract states.
        let data = match unsafe { abi::slice(data, len) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        super::mutate(|events| {
            events.set_effect_param(
                AudioEventId::from_raw(event),
                slot as usize,
                index(events, event, slot, parameter)?,
                data,
            )
        })
    })
}

/// Returns the required length. An undersized destination is left untouched.
/// Set `default_value` to 1 to read the descriptor default instead of the live value.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes and must not alias engine storage.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_event_get_effect_param_data(
    event: u32,
    slot: u32,
    parameter: u32,
    default_value: u8,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        if default_value > 1 {
            value::invalid("invalid event parameter data read options");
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
        super::read(|events| {
            let data = if default_value != 0 {
                acacia_audio_effects::engine::default_value(events.effect_param_info(
                    AudioEventId::from_raw(event),
                    slot as usize,
                    index(events, event, slot, parameter)?,
                )?)
            } else {
                events.effect_param(
                    AudioEventId::from_raw(event),
                    slot as usize,
                    index(events, event, slot, parameter)?,
                )?
            };
            let AudioEffectParameterValue::Data(data) = data else {
                return Err(invalid_parameter());
            };
            Ok(abi::copy_exact(out, &data).required as i32)
        })
        .unwrap_or(-1)
    })
}
