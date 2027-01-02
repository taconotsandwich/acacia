//! The capture exports: the managed twin of bus capture to WAV on
//! `AudioMixer`.

use crate::ffi_types::FfiAudioCaptureStatus;
#[cfg(feature = "wav")]
use acacia_audio_core::engine::RawId as _;
#[cfg(feature = "wav")]
use acacia_ffi_abi as abi;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
#[cfg(feature = "wav")]
use acacia_scripting_core::error_buffer::set_last_error;

use super::FFI_ERROR_BOOL;
#[cfg(feature = "wav")]
use super::mixer;
use crate::value;
#[cfg(feature = "wav")]
use acacia_audio_core::AudioBusId;
#[cfg(feature = "wav")]
use acacia_audio_mixer::{mixer::capture::AudioCaptureOptions, mixer::capture::AudioCaptureStatus};
#[cfg(feature = "wav")]
use acacia_audio_pcm::AudioCaptureFormat;

#[cfg(not(feature = "wav"))]
fn disabled() -> StatusCode {
    value::invalid("bus capture requires the audio_wav build feature")
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_set_capture_paused(bus: u32, paused: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            if paused > 1 {
                return value::invalid("capture paused must be 0 or 1");
            }
            mixer::mutate(|mixer| mixer.set_capture_paused(AudioBusId::from_raw(bus), paused != 0))
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (bus, paused);
            disabled()
        }
    })
}

/// Write the bus's post-fader output to a WAV file at `path`, closing a
/// capture already running there. `format` is Int16 0 or Float32 1.
///
/// # Safety
/// `path` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_start_capture(
    bus: u32,
    path: *const u8,
    len: i32,
    format: u8,
    buffer_ms: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            let format = match format {
                0 => AudioCaptureFormat::Int16,
                1 => AudioCaptureFormat::Float32,
                _ => return value::invalid("audio capture format must be 0 or 1"),
            };
            // SAFETY: the caller passes `path` as null or readable for `len`
            // bytes, as this export's contract states.
            let path = match value::name("path", unsafe { abi::utf8(path, len) }) {
                Ok(path) => path,
                Err(status) => return status,
            };
            let options = AudioCaptureOptions::default()
                .with_format(format)
                .with_buffer_ms(buffer_ms);
            mixer::mutate(|mixer| mixer.start_capture(AudioBusId::from_raw(bus), path, &options))
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (bus, path, len, format, buffer_ms);
            disabled()
        }
    })
}

/// Close the bus's file and write where the capture ended to `out`: 1
/// written, 0 when no capture ran on the bus, -1 on failure. When the
/// writer failed, `has_error` is set and its message waits in the last
/// error, since the mixer no longer holds it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_stop_capture(bus: u32, out: Out<'_, FfiAudioCaptureStatus>) -> i32 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            // Checked first: a stopped capture cannot be stopped again to
            // fetch the status a null pointer lost.
            let Ok(out) = value::output(out) else {
                return -1;
            };
            let result = mixer::change(|mixer| mixer.stop_capture(AudioBusId::from_raw(bus))).map(|status| {
                status.map(|status| {
                    if let Some(error) = &status.error {
                        set_last_error(error);
                    }
                    ffi_status(&status)
                })
            });
            value::write_optional(out, result)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (bus, out);
            disabled();
            -1
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_is_capture_running(bus: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            mixer::read(|mixer| Ok(u8::from(mixer.capture_running(AudioBusId::from_raw(bus)))))
                .unwrap_or(FFI_ERROR_BOOL)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = bus;
            disabled();
            FFI_ERROR_BOOL
        }
    })
}

/// Where the bus's capture stands: 1 written, 0 without a capture, -1 on
/// failure. The error of a failed writer reads through
/// `acacia_audio_mixer_get_capture_error`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_capture_status(bus: u32, out: Out<'_, FfiAudioCaptureStatus>) -> i32 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            let status = mixer::read(|mixer| Ok(mixer.capture_status(AudioBusId::from_raw(bus))));
            value::write_optional(out, status.map(|status| status.as_ref().map(ffi_status)))
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (bus, out);
            disabled();
            -1
        }
    })
}

/// The message of the error that ended the bus's capture early, through
/// the two-call text protocol; empty without one or without a capture.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_mixer_get_capture_error(bus: u32, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            mixer::read(|mixer| {
                let error = mixer
                    .capture_status(AudioBusId::from_raw(bus))
                    .and_then(|status| status.error)
                    .unwrap_or_default();
                Ok(value::copy_text(&error, out))
            })
            .unwrap_or(-1)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (bus, out, capacity);
            disabled();
            -1
        }
    })
}

#[cfg(feature = "wav")]
pub(super) fn ffi_status(status: &AudioCaptureStatus) -> FfiAudioCaptureStatus {
    FfiAudioCaptureStatus {
        frames: status.frames,
        dropped_frames: status.dropped_frames,
        finished: u8::from(status.finished),
        has_error: u8::from(status.error.is_some()),
        paused: u8::from(status.paused),
    }
}

#[cfg(test)]
#[path = "../tests/device/ffi_capture.rs"]
pub(crate) mod tests;
