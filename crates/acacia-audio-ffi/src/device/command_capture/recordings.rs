use crate::ffi_types::{
    FfiAudioCaptureStatus, FfiAudioPcmFormat, FfiAudioPcmRead, FfiAudioPcmStatus, FfiAudioRecordingStatus,
};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, IdOut, Out};
use acacia_scripting_core::error_buffer::report;

use super::{replay::with_replay, value};

/// Returns 1 for a PCM tap, 0 if absent, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_pcm_format(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioPcmFormat>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        value::write_optional(
            out,
            with_replay(id, |replay| {
                Ok(replay.pcm_format(analyzer).map(|format| FfiAudioPcmFormat {
                    sample_rate: format.sample_rate,
                    channels: format.channels,
                }))
            }),
        )
    })
}

/// Returns 1 for a PCM tap, 0 if absent, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_pcm_status(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioPcmStatus>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        value::write_optional(
            out,
            with_replay(id, |replay| {
                Ok(replay.pcm_status(analyzer).map(|status| FfiAudioPcmStatus {
                    available_frames: status.available_frames as u64,
                    dropped_frames: status.dropped_frames,
                    finished: u8::from(status.finished),
                }))
            }),
        )
    })
}

/// Read PCM admitted during the captured interval. Invalid destinations do not
/// consume samples; replayed overflow decisions are independent of read timing.
/// # Safety
/// `samples` must be null or point to `sample_count` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_replay_read_pcm(
    id: u64,
    analyzer: u64,
    samples: *mut f32,
    sample_count: u32,
    out: Out<'_, FfiAudioPcmRead>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `samples` as null or writable for
        // `sample_count` floats, as this export's contract states.
        let buffer = match unsafe { abi::slice_mut(samples, sample_count) } {
            Ok(buffer) => buffer,
            Err(err) => return report("samples", err),
        };
        let result = with_replay(id, |replay| replay.read_pcm(analyzer, buffer)).map(super::super::pcm::encode_read);
        value::write(out, result)
    })
}

/// Returns 1 for a recording, 0 if absent or taken, or -1 on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_recording_status(
    id: u64,
    analyzer: u64,
    out: Out<'_, FfiAudioRecordingStatus>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        value::write_optional(
            out,
            with_replay(id, |replay| {
                Ok(replay.recording_status(analyzer).map(super::super::recording::encode))
            }),
        )
    })
}

/// After replay finishes, consume a recorded take and publish an owned asset.
/// The clip contains only frames admitted during the captured interval. Release
/// the asset handle with acacia_asset_handle_release; it outlives this replay. Null
/// outputs are rejected before consuming the recording.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_take_recording(
    id: u64,
    analyzer: u64,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
    out_status: Out<'_, FfiAudioRecordingStatus>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        if out_status.is_null() {
            return report("out_status", ArgError::Null { len: None });
        }
        match with_replay(id, |replay| replay.take_recording(analyzer)) {
            Ok(recorded) => {
                let status = super::super::clip::publish_audio_clip(recorded.clip, out_id, out_handle);
                if status == StatusCode::Ok {
                    out_status.write(super::super::recording::encode(recorded.status));
                }
                status
            }
            Err(status) => status,
        }
    })
}

/// Export a file tap after replay finishes. Repeated exports are allowed;
/// failure leaves retained samples available for another destination.
/// # Safety
/// `path` must be null or point to `length` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_replay_export_capture(
    id: u64,
    analyzer: u64,
    path: *const u8,
    length: i32,
    out: Out<'_, FfiAudioCaptureStatus>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        #[cfg(feature = "wav")]
        {
            // SAFETY: the caller passes `path` as null or readable for `length`
            // bytes, as this export's contract states.
            let path = match value::name("path", unsafe { abi::utf8(path, length) }) {
                Ok(path) => path,
                Err(status) => return status,
            };
            let status = with_replay(id, |replay| replay.export_capture(analyzer, path)).map(|status| {
                if let Some(error) = &status.error {
                    acacia_scripting_core::error_buffer::set_last_error(error);
                }
                super::super::capture::ffi_status(&status)
            });
            value::write(out, status)
        }
        #[cfg(not(feature = "wav"))]
        {
            let _ = (id, analyzer, path, length, out);
            value::invalid("capture export requires the audio_wav build feature")
        }
    })
}
