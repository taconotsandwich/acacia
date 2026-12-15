//! The output device exports: the managed twin of the output side of
//! `AudioState`.

use crate::conversions::IntoFfi;
use core::mem::MaybeUninit;

use crate::ffi_types::{FfiAudioOutputFormat, FfiAudioPcmFormat, FfiAudioSpeakerLayout};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_resource;

use super::{status, status_from_audio_error};
use crate::value;
use acacia_audio_device::AudioState;

/// Backend code, 255 for no fallback, or -1 without readable state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_output_fallback_backend() -> i32 {
    acacia_scripting_core::abi::guard(|| {
        status::read(|state| state.output_fallback_backend().map_or(255, |backend| backend as i32)).unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_output_fallback_backend(backend: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let backend = match backend {
            255 => None,
            value => match acacia_audio_mixer::backend::AudioBackend::try_from(value) {
                Ok(value) => Some(value),
                Err(error) => return status_from_audio_error(error),
            },
        };
        match write_resource::<AudioState, _>(|state| state.set_output_fallback_backend(backend)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(error)) => status_from_audio_error(error),
            Err(_) => {
                set_last_error("AudioState resource or world not found");
                StatusCode::InternalError
            }
        }
    })
}

/// AudioSessionState discriminant, or -1 when the state is unavailable.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_session_state() -> i32 {
    acacia_scripting_core::abi::guard(|| status::read(|state| state.session_state() as i32).unwrap_or(-1))
}

/// The last session activation failure; empty when there is none.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_session_error(out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        status::read(|state| value::copy_text(state.session_error().as_deref().unwrap_or(""), out)).unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_resume_session() -> StatusCode {
    acacia_scripting_core::abi::guard(|| match status::read(AudioState::resume_session) {
        Ok(Ok(())) => StatusCode::Ok,
        Ok(Err(error)) => status_from_audio_error(error),
        Err(status) => status,
    })
}

/// 1 if the runtime supports device selection, 0 otherwise, or 255 without state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_output_device_selection_supported() -> u8 {
    acacia_scripting_core::abi::guard(|| {
        status::read(|state| u8::from(state.output_device_selection_supported())).unwrap_or(255)
    })
}

/// 0 realtime, 1 manual, 255 without a renderer, or -1 without readable state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_output_mode() -> i32 {
    acacia_scripting_core::abi::guard(|| {
        status::read(|state| state.output_mode().map_or(255, |mode| mode as i32)).unwrap_or(-1)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_output_mode(mode: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mode = match acacia_audio_mixer::AudioOutputMode::try_from(mode) {
            Ok(mode) => mode,
            Err(error) => return status_from_audio_error(error),
        };
        match write_resource::<AudioState, _>(|state| state.set_output_mode(mode)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(error)) => status_from_audio_error(error),
            Err(_) => {
                set_last_error("AudioState resource or world not found");
                StatusCode::InternalError
            }
        }
    })
}

/// 0 or 1, or 255 without readable state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_output_mode_pending() -> u8 {
    acacia_scripting_core::abi::guard(|| status::read(|state| u8::from(state.output_mode_pending())).unwrap_or(255))
}

/// Fill whole interleaved frames at the fixed mixer format in manual mode.
/// Explicit pause fills silence without advancing the clock.
///
/// # Safety
/// `samples` must hold `sample_count` writable floats; null is allowed for zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_render(samples: *mut f32, sample_count: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `samples` as writable for `sample_count`
        // floats, as this export's contract states.
        let output = match unsafe { abi::slice_mut(samples, sample_count) } {
            Ok(output) => output,
            Err(err) => return report("samples", err),
        };
        match status::read(|state| state.render_into(output)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(error)) => status_from_audio_error(error),
            Err(status) => status,
        }
    })
}

/// Copy a text of the state out; -1 when the state cannot be read.
fn copy_state_text(
    text: impl for<'a> FnOnce(&'a AudioState) -> &'a str,
    out: Result<&mut [MaybeUninit<u8>], ArgError>,
) -> i32 {
    status::read(|state| value::copy_text(text(state), out)).unwrap_or(-1)
}

/// Returns 1 with `out` written when an output is open, 0 when none is,
/// and -1 when the state cannot be read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_output_format(out: Out<'_, FfiAudioOutputFormat>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let format = status::read(|state| {
            state.output_format().map(|format| FfiAudioOutputFormat {
                buffering: format.buffering.into_ffi(),
                sample_rate: format.sample_rate,
                channels: format.channels,
                backend: format.backend as u8,
            })
        });
        value::write_optional(out, format)
    })
}

/// Returns 1 with the fixed mixer format, 0 without a renderer, or -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_mix_format(out: Out<'_, FfiAudioPcmFormat>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let format = status::read(|state| {
            state.mix_format().map(|format| FfiAudioPcmFormat {
                sample_rate: format.sample_rate,
                channels: format.channels,
            })
        });
        value::write_optional(out, format)
    })
}

/// Returns 1 with the mixer speaker layout, 0 without a renderer, or -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_mix_layout(out: Out<'_, FfiAudioSpeakerLayout>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let layout = status::read(|state| state.mix_layout().map(|layout| IntoFfi::into_ffi(&layout)));
        value::write_optional(out, layout)
    })
}

/// The id of the open output's device; empty without an open output.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_output_device_id(out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        copy_state_text(
            |state| state.output_format().map_or("", |format| &format.device_id),
            out,
        )
    })
}

/// The name of the open output's device; empty without an open output.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_output_device_name(out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        copy_state_text(
            |state| state.output_format().map_or("", |format| &format.device_name),
            out,
        )
    })
}

/// Why the last output request failed; 0 when it did not.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_get_output_error(out: *mut u8, capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        copy_state_text(|state| state.output_error().unwrap_or(""), out)
    })
}

/// Ask for the output to move to `device`, or to the host default when
/// `len` is 0. `backend` is an AudioBackend code, or 255 to infer the host
/// from the device id or platform default.
///
/// # Safety
/// `device` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_switch_output_device(device: *const u8, len: i32, backend: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let backend = match backend {
            255 => None,
            value => match acacia_audio_mixer::backend::AudioBackend::try_from(value) {
                Ok(value) => Some(value),
                Err(error) => return status_from_audio_error(error),
            },
        };
        // SAFETY: the caller passes `device` as null or readable for `len` bytes,
        // as this export's contract states.
        let device = match value::optional_name("device", unsafe { abi::utf8(device, len) }) {
            Ok(device) => device,
            Err(status) => return status,
        };
        match write_resource::<AudioState, _>(|state| state.switch_output_device(device, backend)) {
            Ok(Ok(())) => StatusCode::Ok,
            Ok(Err(error)) => status_from_audio_error(error),
            Err(_) => {
                set_last_error("AudioState resource or world not found");
                StatusCode::InternalError
            }
        }
    })
}
