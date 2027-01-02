use crate::ffi_types::{FfiAudioPcmFormat, FfiAudioPcmRead, FfiAudioPcmStatus};
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{self as abi, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{write_resource_optional, write_world};

use super::status_from_audio_error;
use crate::value;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_device::AudioMixer;
use acacia_audio_pcm::AudioPcmOptions;
use acacia_audio_pcm::AudioPcmRead;
use acacia_audio_pcm::AudioPcmSubscription;
use acacia_audio_pcm::managed::ManagedSubscriptions;

fn missing() -> StatusCode {
    set_last_error("audio PCM subscriptions or world not found");
    StatusCode::InternalError
}

fn change<T>(
    id: u64,
    operation: impl FnOnce(&mut AudioPcmSubscription) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    write_resource_optional::<ManagedSubscriptions, _>(|registry| {
        let subscription = registry.entries.get_mut(&id).ok_or(AudioError::InvalidParameter {
            name: "subscription",
            reason: "unknown or released PCM subscription",
        })?;
        operation(
            subscription
                .get_mut()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    })
    .flatten()
    .ok_or_else(missing)?
    .map_err(status_from_audio_error)
}

pub(super) fn encode_read(read: AudioPcmRead) -> FfiAudioPcmRead {
    FfiAudioPcmRead {
        source_frame: read.source_frame,
        host_time_nanos: read.host_time_nanos,
        dsp_sample: read.dsp_sample,
        dropped_frames: read.dropped_frames,
        frames: read.frames as u32,
        dsp_sample_rate: read.dsp_sample_rate,
        discontinuous: u8::from(read.discontinuous),
        timestamp_source: read.timestamp_source as u8,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_subscribe_pcm(bus: u32, capacity_frames: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        subscribe_to::<AudioMixer>(out, |mixer| {
            mixer.subscribe_pcm(
                AudioBusId::from_raw(bus),
                AudioPcmOptions::default().with_capacity_frames(capacity_frames),
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_subscribe_pcm(voice: u32, capacity_frames: u32, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        subscribe_to::<acacia_audio_device::Audio>(out, |audio| {
            acacia_audio_device::AudioState::of_mut(audio).subscribe_pcm(
                acacia_audio_core::AudioVoiceId::from_raw(voice),
                AudioPcmOptions::default().with_capacity_frames(capacity_frames),
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_subscribe_pcm(
    session: u64,
    capacity_frames: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        subscribe_to::<acacia_audio_io::AudioInput>(out, |input| {
            acacia_audio_io::engine::managed_input(input, acacia_audio_io::AudioInputSessionId::from_raw(session))?
                .subscribe_pcm(AudioPcmOptions::default().with_capacity_frames(capacity_frames))
        })
    })
}

fn subscribe_to<R: acacia_ecs::Resource>(
    out: Out<'_, u64>,
    operation: impl FnOnce(&mut R) -> Result<AudioPcmSubscription, AudioError>,
) -> StatusCode {
    register::<R, _>(out, operation, ManagedSubscriptions::insert)
}

pub(super) fn register<R: acacia_ecs::Resource, T>(
    out: Out<'_, u64>,
    operation: impl FnOnce(&mut R) -> Result<T, AudioError>,
    insert: impl FnOnce(&mut ManagedSubscriptions, T) -> u64,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let result = write_world(|world| {
        let resources = world.resources();
        let mut registry = resources.borrow_mut::<ManagedSubscriptions>()?;
        let mut source = resources.borrow_mut::<R>()?;
        Some(operation(&mut source).map(|subscription| insert(&mut registry, subscription)))
    })
    .flatten()
    .ok_or_else(missing)
    .and_then(|result| result.map_err(status_from_audio_error));
    value::write(out, result)
}

/// # Safety
/// `samples` must be null or point to `len` writable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_pcm_read(
    id: u64,
    samples: *mut f32,
    len: i32,
    out: Out<'_, FfiAudioPcmRead>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `samples` as null or writable for `len`
        // floats, as this export's contract states.
        let buffer = match unsafe { abi::slice_mut(samples, len) } {
            Ok(buffer) => buffer,
            Err(err) => return report("samples", err),
        };
        let result = change(id, |subscription| subscription.read(buffer)).map(encode_read);
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_get_format(id: u64, out: Out<'_, FfiAudioPcmFormat>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = change(id, |subscription| {
            let format = subscription.format();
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
pub extern "C" fn acacia_audio_pcm_get_status(id: u64, out: Out<'_, FfiAudioPcmStatus>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = change(id, |subscription| {
            let status = subscription.status();
            Ok(FfiAudioPcmStatus {
                available_frames: status.available_frames as u64,
                dropped_frames: status.dropped_frames,
                finished: u8::from(status.finished),
            })
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_stop(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        change(id, |subscription| {
            subscription.stop();
            Ok(())
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_release(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource_optional::<ManagedSubscriptions, _>(|registry| {
            if registry.entries.remove(&id).is_some() {
                StatusCode::Ok
            } else {
                value::invalid("unknown or released PCM subscription")
            }
        })
        .flatten()
        .unwrap_or_else(missing)
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_pcm.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "../tests/device/voice_pcm.rs"]
mod voice_tests;
