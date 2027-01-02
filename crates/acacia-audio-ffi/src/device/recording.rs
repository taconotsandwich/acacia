use crate::ffi_types::{FfiAudioPcmFormat, FfiAudioRecordingStatus};
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{ArgError, IdOut, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_resource_optional;

use super::{pcm, status_from_audio_error};
use crate::value;
use acacia_audio_core::AudioError;
use acacia_audio_pcm::managed::ManagedSubscriptions;
use acacia_audio_pcm::recording::AudioRecording;
use acacia_audio_pcm::recording::AudioRecordingOptions;
use acacia_audio_pcm::recording::AudioRecordingStatus;
pub(crate) fn change_recordings<T>(
    operation: impl FnOnce(&mut ManagedSubscriptions) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    write_resource_optional::<ManagedSubscriptions, _>(operation)
        .flatten()
        .ok_or_else(|| {
            set_last_error("audio recordings or world not found");
            StatusCode::InternalError
        })?
        .map_err(status_from_audio_error)
}

fn unknown() -> AudioError {
    AudioError::InvalidParameter {
        name: "recording",
        reason: "unknown or released recording",
    }
}

fn with_recording<T>(
    id: u64,
    operation: impl FnOnce(&mut AudioRecording) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    change_recordings(|registry| {
        operation(
            registry
                .recordings
                .get_mut(&id)
                .ok_or_else(unknown)?
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    })
}

pub(super) fn encode(status: AudioRecordingStatus) -> FfiAudioRecordingStatus {
    FfiAudioRecordingStatus {
        frames: status.frames,
        max_frames: status.max_frames,
        dropped_frames: status.dropped_frames,
        discontinuities: status.discontinuities,
        paused: u8::from(status.paused),
        finished: u8::from(status.finished),
        limit_reached: u8::from(status.limit_reached),
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_start_recording(bus: u32, max_frames: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        pcm::register::<acacia_audio_device::AudioMixer, _>(
            out,
            |source| {
                source.start_recording(
                    acacia_audio_core::AudioBusId::from_raw(bus),
                    AudioRecordingOptions::default().with_max_frames(max_frames),
                )
            },
            ManagedSubscriptions::insert_recording,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_start_recording(voice: u32, max_frames: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        pcm::register::<acacia_audio_device::Audio, _>(
            out,
            |source| {
                acacia_audio_device::AudioState::of_mut(source).start_voice_recording(
                    acacia_audio_core::AudioVoiceId::from_raw(voice),
                    AudioRecordingOptions::default().with_max_frames(max_frames),
                )
            },
            ManagedSubscriptions::insert_recording,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_start_recording(session: u64, max_frames: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        pcm::register::<acacia_audio_io::AudioInput, _>(
            out,
            |source| {
                acacia_audio_io::engine::managed_input(source, acacia_audio_io::AudioInputSessionId::from_raw(session))?
                    .start_recording(AudioRecordingOptions::default().with_max_frames(max_frames))
            },
            ManagedSubscriptions::insert_recording,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_recording_get_format(id: u64, out: Out<'_, FfiAudioPcmFormat>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = with_recording(id, |recording| {
            let format = recording.format();
            Ok(FfiAudioPcmFormat {
                sample_rate: format.sample_rate,
                channels: format.channels,
            })
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_recording_get_status(id: u64, out: Out<'_, FfiAudioRecordingStatus>) -> StatusCode {
    acacia_ffi_abi::guard(|| value::write(out, with_recording(id, |recording| Ok(encode(recording.status())))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_recording_set_paused(id: u64, paused: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if paused > 1 {
            return value::invalid("recording paused must be 0 or 1");
        }
        with_recording(id, |recording| recording.set_paused(paused != 0))
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_recording_stop(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_recording(id, |recording| {
            recording.stop();
            Ok(())
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

/// Consume this take and publish an owned audio asset. Null outputs leave
/// the recording intact. Release the resulting asset with `acacia_asset_handle_release`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_recording_finish(
    id: u64,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
    out_status: Out<'_, FfiAudioRecordingStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        if out_status.is_null() {
            return report("out_status", ArgError::Null { len: None });
        }
        let result = change_recordings(|registry| {
            let recording = registry
                .recordings
                .remove(&id)
                .ok_or_else(unknown)?
                .into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Ok(recording.finish())
        });
        match result {
            Err(error) => error,
            Ok(recorded) => {
                let result = super::clip::publish_audio_clip(recorded.clip.into(), out_id, out_handle);
                if result == StatusCode::Ok {
                    out_status.write(encode(recorded.status));
                }
                result
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_recording_release(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        change_recordings(|registry| registry.recordings.remove(&id).ok_or_else(unknown).map(drop))
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_recording.rs"]
pub(crate) mod tests;
