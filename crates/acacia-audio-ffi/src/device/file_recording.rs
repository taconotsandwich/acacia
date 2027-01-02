//! The input file recording exports: the managed twin of
//! `AudioInputSession::start_file_recording`.

use crate::ffi_types::{FfiAudioFileRecordingStatus, FfiAudioPcmFormat};
#[cfg(feature = "wav")]
use acacia_audio_core::engine::RawId as _;
#[cfg(feature = "wav")]
use acacia_ffi_abi as abi;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
#[cfg(feature = "wav")]
use acacia_scripting_core::error_buffer::set_last_error;

#[cfg(feature = "wav")]
use super::{pcm, recording::change_recordings};
use crate::value;
#[cfg(feature = "wav")]
use acacia_audio_core::AudioError;
#[cfg(feature = "wav")]
use acacia_audio_io::AudioInputSessionId;
#[cfg(feature = "wav")]
use acacia_audio_pcm::AudioCaptureFormat;
#[cfg(feature = "wav")]
use acacia_audio_pcm::file_recording::AudioFileRecording;
#[cfg(feature = "wav")]
use acacia_audio_pcm::file_recording::AudioFileRecordingOptions;
#[cfg(feature = "wav")]
use acacia_audio_pcm::file_recording::AudioFileRecordingStatus;
#[cfg(feature = "wav")]
use acacia_audio_pcm::managed::ManagedSubscriptions;

#[cfg(not(feature = "wav"))]
fn disabled() -> StatusCode {
    value::invalid("input file recording requires the audio_wav build feature")
}

#[cfg(feature = "wav")]
fn unknown() -> AudioError {
    AudioError::InvalidParameter {
        name: "file_recording",
        reason: "unknown or released file recording",
    }
}

#[cfg(feature = "wav")]
fn with_recording<T>(id: u64, operation: impl FnOnce(&AudioFileRecording) -> T) -> Result<T, StatusCode> {
    change_recordings(|registry| {
        let recording = registry
            .file_recordings
            .get_mut(&id)
            .ok_or_else(unknown)?
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Ok(operation(recording))
    })
}

#[cfg(feature = "wav")]
fn encode(value: &AudioFileRecordingStatus) -> FfiAudioFileRecordingStatus {
    FfiAudioFileRecordingStatus {
        frames: value.frames,
        max_frames: value.max_frames,
        dropped_frames: value.dropped_frames,
        queue_dropped_frames: value.queue_dropped_frames,
        discontinuities: value.discontinuities,
        finished: u8::from(value.finished),
        limit_reached: u8::from(value.limit_reached),
        has_error: u8::from(value.error.is_some()),
    }
}

/// Record the session's input into a new WAV at `path` and its timing
/// journal beside it. `format` is Int16 0 or Float32 1.
///
/// # Safety
/// `path` must be null or point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_start_file_recording(
    session: u64,
    path: *const u8,
    len: i32,
    format: u8,
    buffer_ms: u32,
    max_frames: u64,
    out: Out<'_, u64>,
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
            let options = AudioFileRecordingOptions::default()
                .with_format(format)
                .with_buffer_ms(buffer_ms)
                .with_max_frames(max_frames);
            pcm::register::<acacia_audio_io::AudioInput, _>(
                out,
                |input| {
                    acacia_audio_io::engine::managed_input(input, AudioInputSessionId::from_raw(session))?
                        .start_file_recording(path, options)
                },
                ManagedSubscriptions::insert_file_recording,
            )
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (session, path, len, format, buffer_ms, max_frames, out);
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_file_recording_get_format(id: u64, out: Out<'_, FfiAudioPcmFormat>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            let result = with_recording(id, |recording| {
                let format = recording.format();
                FfiAudioPcmFormat {
                    sample_rate: format.sample_rate,
                    channels: format.channels,
                }
            });
            value::write(out, result)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (id, out);
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_file_recording_get_status(
    id: u64,
    out: Out<'_, FfiAudioFileRecordingStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            value::write(out, with_recording(id, |recording| encode(&recording.status())))
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (id, out);
            disabled()
        }
    })
}

/// # Safety
/// Non-null `out` holds `capacity` bytes. Returns required UTF-8 bytes or -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_file_recording_get_error(id: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            // SAFETY: the caller passes `out` as null or writable for `capacity`
            // bytes, as this export's contract states.
            let out = unsafe { abi::query_out_slice(out, capacity) };
            with_recording(id, |recording| {
                value::copy_text(&recording.status().error.unwrap_or_default(), out)
            })
            .unwrap_or(-1)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (id, out, capacity);
            disabled();
            -1
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_file_recording_stop(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            with_recording(id, AudioFileRecording::stop)
                .err()
                .unwrap_or(StatusCode::Ok)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = id;
            disabled()
        }
    })
}

/// Consume the handle after draining and closing both files. Disk failure is
/// returned in `has_error` and the last-error buffer. A null output preserves
/// the handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_file_recording_finish(id: u64, out: Out<'_, FfiAudioFileRecordingStatus>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            // Checked first: a finished recording cannot be finished again to
            // fetch the status a null pointer lost.
            let out = match value::output(out) {
                Ok(out) => out,
                Err(status) => return status,
            };
            let result = change_recordings(|registry| {
                Ok(registry
                    .file_recordings
                    .remove(&id)
                    .ok_or_else(unknown)?
                    .into_inner()
                    .unwrap_or_else(std::sync::PoisonError::into_inner))
            })
            .map(|recording| {
                let status = recording.finish();
                if let Some(error) = &status.error {
                    set_last_error(error);
                }
                encode(&status)
            });
            value::write(out, result)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (id, out);
            disabled()
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_file_recording_release(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        #[cfg(feature = "wav")]
        {
            change_recordings(|registry| registry.file_recordings.remove(&id).ok_or_else(unknown).map(drop))
                .err()
                .unwrap_or(StatusCode::Ok)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = id;
            disabled()
        }
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_file_recording.rs"]
pub(crate) mod tests;
