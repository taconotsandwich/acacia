use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioConcurrencyOptions, FfiAudioPcmStreamOptions, FfiAudioPcmStreamStatus,
};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_pcm::engine::pcm_stream_voice;
use acacia_ffi_abi::{self as abi, ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_resource_optional;

use super::status_from_audio_error;
use crate::value;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_device::AudioState;
use acacia_audio_pcm::managed::ManagedSubscriptions;
use acacia_audio_pcm::push::AudioPcmStream;
use acacia_audio_pcm::push::AudioPcmStreamOptions;

fn missing() -> StatusCode {
    set_last_error("audio PCM registry or world not found");
    StatusCode::InternalError
}

fn change<T>(id: u64, operation: impl FnOnce(&mut AudioPcmStream) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    write_resource_optional::<ManagedSubscriptions, _>(|registry| {
        let stream = registry.streams.get_mut(&id).ok_or(AudioError::InvalidParameter {
            name: "stream",
            reason: "unknown or released PCM stream",
        })?;
        operation(stream.get_mut().unwrap_or_else(std::sync::PoisonError::into_inner))
    })
    .flatten()
    .ok_or_else(missing)?
    .map_err(status_from_audio_error)
}

/// # Safety
///
/// A non-null `concurrency` has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_pcm_stream_open(
    options: In<'_, FfiAudioPcmStreamOptions>,
    concurrency: In<'_, FfiAudioConcurrencyOptions>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    out: Out<'_, u64>,
    voice: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let options = match abi::required(options) {
            Ok(options) => options,
            Err(err) => return report("options", err),
        };
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        if voice.is_null() {
            return report("voice", ArgError::Null { len: None });
        }
        let fade_in = match crate::conversions::fade::resolve_fade(options.fade_in_seconds, options.fade_shape) {
            Ok(fade) => fade,
            Err(error) => return status_from_audio_error(error),
        };
        // SAFETY: the caller passes the concurrency groups as this export's
        // contract states.
        let concurrency = match unsafe { super::concurrency::resolve_options(concurrency) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        let ambisonic = match super::ambisonics::resolve(ambisonic) {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        let options = {
            let mut options = AudioPcmStreamOptions::default()
                .with_concurrency(concurrency)
                .with_sample_rate(options.sample_rate)
                .with_channels(options.channels)
                .with_latency_ms(options.latency_ms)
                .with_bus(AudioBusId::from_raw(options.bus))
                .with_volume(options.volume)
                .with_priority(acacia_audio_core::AudioPriority::new(options.priority))
                .with_fade_in(fade_in);
            options.ambisonic = ambisonic;
            options
        };
        let mut voice_id = 0;
        let result = super::pcm::register::<acacia_audio_device::Audio, _>(
            out,
            |audio| {
                let stream = AudioState::of_mut(audio).play_pcm_stream(options)?;
                voice_id = pcm_stream_voice(&stream).raw();
                Ok(stream)
            },
            ManagedSubscriptions::insert_stream,
        );
        if result == StatusCode::Ok {
            voice.write(voice_id);
        }
        result
    })
}

/// # Safety
/// `samples` must be null with zero `len`, or point to `len` readable floats.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_pcm_stream_write(
    id: u64,
    samples: *const f32,
    len: i32,
    written: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let written = match value::output(written) {
            Ok(written) => written,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `samples` as null with zero `len` or readable
        // for `len` floats, as this export's contract states.
        let samples = match unsafe { abi::slice(samples, len) } {
            Ok(samples) => samples,
            Err(err) => return report("samples", err),
        };
        value::write(
            written,
            change(id, |stream| Ok(stream.write_interleaved(samples) as u32)),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_stream_get_status(id: u64, out: Out<'_, FfiAudioPcmStreamStatus>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = change(id, |stream| {
            let status = stream.status();
            let format = stream.format();
            Ok(FfiAudioPcmStreamStatus {
                capacity_frames: status.capacity_frames as u64,
                buffered_frames: status.buffered_frames as u64,
                writable_frames: status.writable_frames as u64,
                underrun_frames: status.underrun_frames,
                generation: status.generation,
                cursor_generation: status.cursor.map_or(0, |cursor| cursor.generation),
                consumed_frames: status.cursor.map_or(0, |cursor| cursor.consumed_frames),
                sample_rate: format.sample_rate,
                channels: format.channels,
                flags: u8::from(status.finished)
                    | (u8::from(status.voice_finished) << 1)
                    | (u8::from(status.cursor.is_some()) << 2),
            })
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_stream_try_resize_buffer(
    id: u64,
    capacity_frames: u32,
    resized: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let resized = match value::output(resized) {
            Ok(resized) => resized,
            Err(status) => return status,
        };
        value::write(
            resized,
            change(id, |stream| {
                stream.try_resize_buffer(capacity_frames as usize).map(u8::from)
            }),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_stream_flush(id: u64, generation: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let generation = match value::output(generation) {
            Ok(generation) => generation,
            Err(status) => return status,
        };
        value::write(generation, change(id, AudioPcmStream::flush))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_stream_finish(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        change(id, |stream| {
            stream.finish();
            Ok(())
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_pcm_stream_release(id: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource_optional::<ManagedSubscriptions, _>(|registry| {
            if registry.streams.remove(&id).is_some() {
                StatusCode::Ok
            } else {
                value::invalid("unknown or released PCM stream")
            }
        })
        .flatten()
        .unwrap_or_else(missing)
    })
}
