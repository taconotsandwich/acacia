//! The microphone exports: the managed twin of `AudioInput`.

use crate::conversions::IntoFfi;
use acacia_audio_core::AudioInputPermission;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_io::engine::monitor_input;
use acacia_audio_io::engine::monitor_voice;
use core::mem::MaybeUninit;

use crate::ffi_types::{
    FfiAudioConcurrencyOptions, FfiAudioInputDiagnostics, FfiAudioInputDriftStatus, FfiAudioInputFormat,
    FfiAudioInputPosition, FfiAudioPcmRead,
};
use acacia_ecs::Resource;
use acacia_ffi_abi::{self as abi, ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional, write_world};

use super::{FFI_ERROR_BOOL, status_from_audio_error};
use crate::conversions::fade::resolve_fade;
use crate::value;
use acacia_audio_clock::AudioClock;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_device::Audio;
use acacia_audio_io::{AudioInput, AudioInputMonitorOptions, AudioInputSession, AudioInputSessionId};
use acacia_audio_mixer::input::types::AudioInputOptions;
use acacia_audio_voice::drift::AudioInputDriftOptions;

const WITH_STATE: &str = "AudioInput or AudioState resource or world not found";

fn missing(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InternalError
}

fn read_manager<T>(operation: impl FnOnce(&AudioInput) -> T) -> Result<T, StatusCode> {
    read_resource_optional::<AudioInput, _>(operation)
        .flatten()
        .ok_or_else(|| missing("AudioInput resource or world not found"))
}

fn change_manager<T>(operation: impl FnOnce(&mut AudioInput) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    write_resource_optional::<AudioInput, _>(operation)
        .flatten()
        .ok_or_else(|| missing("AudioInput resource or world not found"))?
        .map_err(status_from_audio_error)
}

pub(super) fn read<T>(session: u64, operation: impl FnOnce(&AudioInputSession) -> T) -> Result<T, StatusCode> {
    read_manager(|input| {
        acacia_audio_io::engine::managed_input(input, AudioInputSessionId::from_raw(session)).map(operation)
    })?
    .map_err(status_from_audio_error)
}

fn change<T>(
    session: u64,
    operation: impl FnOnce(&mut AudioInputSession) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    change_manager(|input| {
        operation(acacia_audio_io::engine::managed_input_mut(
            input,
            AudioInputSessionId::from_raw(session),
        )?)
    })
}

/// Run `operation` on the input and the resource it works with, borrowed
/// together; `absent` is the error when either is missing.
fn change_with<R: Resource, T>(
    absent: &str,
    operation: impl FnOnce(&mut AudioInput, &mut R) -> Result<T, AudioError>,
) -> Result<T, StatusCode> {
    write_world(|world| {
        let resources = world.resources();
        let mut input = resources.borrow_mut::<AudioInput>()?;
        let mut other = resources.borrow_mut::<R>()?;
        Some(operation(&mut input, &mut other))
    })
    .flatten()
    .ok_or_else(|| missing(absent))?
    .map_err(status_from_audio_error)
}

fn command(result: Result<(), StatusCode>) -> StatusCode {
    result.err().unwrap_or(StatusCode::Ok)
}

/// Copy a text of the session out; -1 when the session cannot be read.
fn copy_input_text(
    session: u64,
    text: impl FnOnce(&AudioInputSession) -> String,
    out: Result<&mut [MaybeUninit<u8>], ArgError>,
) -> i32 {
    read(session, |input| value::copy_text(&text(input), out)).unwrap_or(-1)
}

/// Undetermined 0, Pending 1, Granted 2, Denied 3, as of this frame; 255
/// when the input cannot be read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_permission() -> u8 {
    acacia_ffi_abi::guard(|| read_manager(|input| permission_code(input.permission())).unwrap_or(FFI_ERROR_BOOL))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_request_permission() -> StatusCode {
    acacia_ffi_abi::guard(|| command(change_manager(AudioInput::request_permission)))
}

/// Open `device`, or the host default when `device_len` is 0, start
/// capturing, and write the new session to `out`. A `sample_rate` of 0
/// follows the output clock. `source_channel` is -1 to retain all channels,
/// otherwise a zero-based device channel captured as mono for every consumer.
///
/// # Safety
/// `device` must be null or point to `device_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_open(
    memory: u64,
    device: *const u8,
    device_len: i32,
    channels: u16,
    source_channel: i32,
    sample_rate: u32,
    latency_ms: u32,
    buffer_size: u32,
    echo_cancellation: u8,
    noise_suppression: u8,
    automatic_gain_control: u8,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        if !(-1..64).contains(&source_channel) {
            return value::invalid("source channel must be -1 for all channels or 0..63");
        }
        // SAFETY: the caller passes `device` as null or readable for `device_len`
        // bytes, as this export's contract states.
        let device = match value::optional_name("device", unsafe { abi::utf8(device, device_len) }) {
            Ok(device) => device,
            Err(status) => return status,
        };
        let processing =
            match super::input_processing::options(echo_cancellation, noise_suppression, automatic_gain_control) {
                Ok(options) => options,
                Err(status) => return status,
            };
        let options = {
            let mut options = AudioInputOptions::default()
                .with_channels(channels)
                .with_latency_ms(latency_ms)
                .with_buffer_size(buffer_size)
                .with_processing(processing);
            options.device = device.map(str::to_owned);
            options.source_channel = u16::try_from(source_channel).ok();
            options.sample_rate = (sample_rate != 0).then_some(sample_rate);
            options
        };
        let memory = match super::memory::resolve(memory) {
            Ok(memory) => memory,
            Err(error) => return error,
        };
        let result = change_with::<AudioClock, _>(
            "AudioInput or AudioClock resource or world not found",
            |input, clock| {
                let session = input.open(&options, clock, &memory)?;
                Ok(acacia_audio_io::engine::retain_managed_input(input, session).raw())
            },
        );
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_stop(session: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        command(change(session, |input| {
            input.stop();
            Ok(())
        }))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_is_capturing(session: u64) -> u8 {
    acacia_ffi_abi::guard(|| read(session, |input| u8::from(input.is_capturing())).unwrap_or(FFI_ERROR_BOOL))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_is_suspended(session: u64) -> u8 {
    acacia_ffi_abi::guard(|| read(session, |input| u8::from(input.is_suspended())).unwrap_or(FFI_ERROR_BOOL))
}

/// Returns 1 with `out` written while capturing, 0 when idle, and -1 when
/// the session cannot be read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_format(session: u64, out: Out<'_, FfiAudioInputFormat>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let format = read(session, |input| {
            input.format().map(|format| FfiAudioInputFormat {
                buffering: format.buffering.into_ffi(),
                device_sample_rate: format.device_sample_rate,
                device_channels: format.device_channels,
                capture_sample_rate: format.capture_sample_rate,
                capture_channels: format.capture_channels,
                sample_rate: format.sample_rate,
                channels: format.channels,
            })
        });
        value::write_optional(out, format)
    })
}

/// The id of the capturing device; empty when idle.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_get_device_id(session: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        copy_input_text(
            session,
            |input| input.format().map_or_else(String::new, |format| format.device_id),
            out,
        )
    })
}

/// The name of the capturing device; empty when idle.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_get_device_name(session: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        copy_input_text(
            session,
            |input| input.format().map_or_else(String::new, |format| format.device_name),
            out,
        )
    })
}

/// Frames waiting in the ring at the stable capture rate, saturating at `i32::MAX`;
/// -1 when the session cannot be read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_available_frames(session: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        read(session, |input| {
            i32::try_from(input.available_frames()).unwrap_or(i32::MAX)
        })
        .unwrap_or(-1)
    })
}

/// Read whole frames into the `len` interleaved samples at `out` and
/// write metadata for the frames written to `info`. The read that finds the
/// device gone closes the capture and fails once with the host's message.
///
/// # Safety
/// `out` must be null or point to `len` writable `f32` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_read(
    session: u64,
    out: *mut f32,
    len: i32,
    info: Out<'_, FfiAudioPcmRead>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if info.is_null() {
            return report("info", ArgError::Null { len: None });
        }
        // SAFETY: the caller passes `out` as null or writable for `len` floats,
        // as this export's contract states.
        let buffer = match unsafe { abi::slice_mut(out, len) } {
            Ok(buffer) => buffer,
            Err(err) => return report("out", err),
        };
        let result = change(session, |input| input.read(buffer)).map(super::pcm::encode_read);
        value::write(info, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_position(session: u64, out: Out<'_, FfiAudioInputPosition>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let position = read(session, |input| {
            let position = input.position();
            FfiAudioInputPosition {
                captured: position.captured,
                consumed: position.consumed,
                dsp_sample: position.dsp_sample,
            }
        });
        value::write(out, position)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_diagnostics(
    session: u64,
    out: Out<'_, FfiAudioInputDiagnostics>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let diagnostics = read(session, |input| {
            let diagnostics = input.diagnostics();
            FfiAudioInputDiagnostics {
                overflow_frames: diagnostics.overflow_frames,
                overflows: diagnostics.overflows,
                monitor_overflow_frames: diagnostics.monitor_overflow_frames,
                monitor_underrun_frames: diagnostics.monitor_underrun_frames,
            }
        });
        value::write(out, diagnostics)
    })
}

/// The host's message from the session's last lost device; 0 when there is
/// none.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_get_error(session: u64, out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        copy_input_text(session, |input| input.error().unwrap_or_default(), out)
    })
}

/// Play the session's microphone on `bus` and write the voice to `out`. A
/// null `out` is rejected before the monitor starts.
///
/// # Safety
///
/// A non-null `concurrency` has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_monitor(
    session: u64,
    bus: u32,
    volume: f32,
    priority: u8,
    fade_ms: u32,
    fade_shape: u8,
    latency_ms: u32,
    drift_max_ppm: f32,
    drift_response_seconds: f32,
    concurrency: In<'_, FfiAudioConcurrencyOptions>,
    out: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let fade_in = match resolve_fade(fade_ms as f32 / 1_000.0, fade_shape) {
            Ok(fade) => fade,
            Err(error) => return status_from_audio_error(error),
        };
        // SAFETY: the caller passes the concurrency groups as this export's
        // contract states.
        let concurrency = match unsafe { super::concurrency::resolve_options(concurrency) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        let options = {
            let mut options = AudioInputMonitorOptions::default()
                .with_concurrency(concurrency)
                .with_bus(AudioBusId::from_raw(bus))
                .with_volume(volume)
                .with_priority(acacia_audio_core::AudioPriority::new(priority))
                .with_fade_in(fade_in)
                .with_latency_ms(latency_ms);
            options.drift = if drift_max_ppm == 0.0 && drift_response_seconds == 0.0 {
                None
            } else {
                Some(
                    AudioInputDriftOptions::default()
                        .with_max_correction_ppm(drift_max_ppm)
                        .with_response_seconds(drift_response_seconds),
                )
            };
            options
        };
        let voice = change_with::<Audio, _>(WITH_STATE, |input, audio| {
            monitor_input(
                acacia_audio_io::engine::managed_input_mut(input, AudioInputSessionId::from_raw(session))?,
                audio,
                &options,
            )
        });
        value::write(out, voice.map(|voice| voice.raw()))
    })
}

/// Stop the monitor voice behind the fade; the capture keeps running.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_stop_monitor(session: u64, fade_ms: u32, fade_shape: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let fade = match resolve_fade(fade_ms as f32 / 1_000.0, fade_shape) {
            Ok(fade) => fade,
            Err(error) => return status_from_audio_error(error),
        };
        command(change_with::<Audio, _>(WITH_STATE, |input, audio| {
            acacia_audio_io::engine::managed_input_mut(input, AudioInputSessionId::from_raw(session))?
                .stop_monitor(audio, fade)
        }))
    })
}

/// Returns 1 with the monitor voice in `out` while one plays, 0 when none
/// does, and -1 when the session cannot be read.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_monitor_voice(session: u64, out: Out<'_, u32>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let voice = read(session, |input| monitor_voice(input).map(|voice| voice.raw()));
        value::write_optional(out, voice)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_release(session: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        command(change_manager(|input| {
            acacia_audio_io::engine::release_managed_input(input, AudioInputSessionId::from_raw(session))
        }))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_close_all() -> StatusCode {
    acacia_ffi_abi::guard(|| {
        command(change_manager(|input| {
            input.close_all();
            Ok(())
        }))
    })
}

/// The host's message from the last failed permission poll; 0 when there is
/// none.
///
/// # Safety
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_input_get_permission_error(out: *mut u8, capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        read_manager(|input| value::copy_text(input.permission_error().unwrap_or(""), out)).unwrap_or(-1)
    })
}

/// Return 1 with drift status, 0 without adaptive monitoring, or -1 on error.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_input_get_monitor_drift(session: u64, out: Out<'_, FfiAudioInputDriftStatus>) -> i32 {
    acacia_ffi_abi::guard(|| {
        let status = read(session, |input| {
            input.monitor_drift().map(|status| FfiAudioInputDriftStatus {
                correction_ppm: status.correction_ppm,
                buffered_frames: status.buffered_frames,
                target_frames: status.target_frames,
                limited: u8::from(status.limited),
            })
        });
        value::write_optional(out, status)
    })
}

/// The managed code of a permission state, `AudioInputPermission` in C#.
pub fn permission_code(state: AudioInputPermission) -> u8 {
    acacia_audio_core::engine::permission_code(state)
}

#[cfg(test)]
#[path = "../tests/device/ffi_input.rs"]
mod tests;
