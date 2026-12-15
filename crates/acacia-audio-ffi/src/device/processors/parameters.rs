use super::*;
use crate::ffi_types::FfiAudioEffectParameterInfo;
use acacia_audio_effects::{dsp::AudioEffectParameterInfo, dsp::AudioEffectParameterShape};

fn parameter<T>(
    id: u64,
    index: u32,
    operation: impl FnOnce(&AudioEffectParameterInfo) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    read(|registry| {
        let parameter = registry
            .get(AudioProcessorId(id))?
            .dsp()?
            .parameters()
            .get(index as usize)
            .ok_or(AudioError::InvalidParameter {
                name: "index",
                reason: "unknown processor parameter",
            })?;
        operation(parameter)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_processor_get_param_info(
    id: u64,
    index: u32,
    out: Out<'_, FfiAudioEffectParameterInfo>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            parameter(id, index, |parameter| {
                Ok(super::super::effects::encode_parameter(parameter))
            }),
        )
    })
}

/// Returns the required length; an undersized destination remains untouched.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_processor_get_param_name(
    id: u64,
    index: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        parameter(id, index, |parameter| {
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            Ok(value::copy_text(&parameter.name, out))
        })
        .unwrap_or(-1)
    })
}

/// Returns the required length; an undersized destination remains untouched.
/// Only data parameters are valid.
///
/// # Safety
/// `out` must be null or writable for `capacity` bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_processor_get_param_data_default(
    id: u64,
    index: u32,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = match unsafe { abi::query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        parameter(id, index, |parameter| {
            let AudioEffectParameterShape::Data { default, .. } = &parameter.shape else {
                return Err(AudioError::InvalidParameter {
                    name: "parameter",
                    reason: "processor parameter is not data",
                });
            };
            Ok(abi::copy_exact(out, &default[..]).required as i32)
        })
        .unwrap_or(-1)
    })
}
