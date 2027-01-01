use super::{FFI_ERROR_BOOL, status_from_audio_error};
use crate::ffi_types::FfiAudioLatencyCompensationStatus;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioError};
use acacia_audio_device::AudioMixer;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;
use acacia_ffi_abi::Out;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource};

pub fn mutate(operation: impl FnOnce(&mut AudioMixer) -> Result<(), AudioError>) -> StatusCode {
    change(operation).map_or_else(|status| status, |()| StatusCode::Ok)
}

pub fn change<T>(operation: impl FnOnce(&mut AudioMixer) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    match write_resource::<AudioMixer, _>(operation) {
        Ok(result) => result.map_err(status_from_audio_error),
        Err(_) => {
            set_last_error("AudioMixer resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

pub fn read<T>(operation: impl FnOnce(&AudioMixer) -> Result<T, AudioError>) -> Result<T, StatusCode> {
    match read_resource_optional::<AudioMixer, _>(operation) {
        Some(Some(result)) => result.map_err(status_from_audio_error),
        _ => {
            set_last_error("AudioMixer resource or world not found");
            Err(StatusCode::InternalError)
        }
    }
}

fn read_bus<T>(bus: u32, read: impl FnOnce(&acacia_audio_mixer_control::control::BusInfo) -> T) -> Option<T> {
    match read_resource_optional::<AudioMixer, _>(|mixer| mixer.bus(AudioBusId::from_raw(bus)).map(read)) {
        Some(Some(Some(value))) => Some(value),
        Some(Some(None)) => {
            set_last_error("audio mixer bus not found");
            None
        }
        _ => {
            set_last_error("AudioMixer resource or world not found");
            None
        }
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_set_bus_volume(bus_id: u32, volume: f32, fade_ms: u32, shape: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(|mixer| {
            mixer.set_bus_volume(
                AudioBusId::from_raw(bus_id),
                volume,
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1_000.0, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_volume(bus_id: u32) -> f32 {
    acacia_ffi_abi::guard(|| read_bus(bus_id, |bus| bus.volume).unwrap_or(f32::NAN))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_set_bus_muted(bus_id: u32, muted: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if muted > 1 {
            set_last_error("muted must be 0 or 1");
            return StatusCode::InvalidArgument;
        }
        mutate(|mixer| mixer.set_bus_muted(AudioBusId::from_raw(bus_id), muted != 0))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_muted(bus_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| read_bus(bus_id, |bus| u8::from(bus.muted)).unwrap_or(FFI_ERROR_BOOL))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_set_bus_soloed(bus_id: u32, soloed: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if soloed > 1 {
            set_last_error("soloed must be 0 or 1");
            return StatusCode::InvalidArgument;
        }
        mutate(|mixer| mixer.set_bus_soloed(AudioBusId::from_raw(bus_id), soloed != 0))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_soloed(bus_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| read_bus(bus_id, |bus| u8::from(bus.soloed)).unwrap_or(FFI_ERROR_BOOL))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_set_bus_paused(bus_id: u32, paused: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if paused > 1 {
            set_last_error("paused must be 0 or 1");
            return StatusCode::InvalidArgument;
        }
        mutate(|mixer| mixer.set_bus_paused(AudioBusId::from_raw(bus_id), paused != 0))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_bus_paused(bus_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| read_bus(bus_id, |bus| u8::from(bus.paused)).unwrap_or(FFI_ERROR_BOOL))
}

/// Align audio routes to a fixed total DSP delay of `frames`; zero disables
/// compensation.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_set_latency_compensation(frames: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| mutate(|mixer| mixer.set_latency_compensation(frames)))
}

/// The latency compensation budget, what the routes require, and its state.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_mixer_get_latency_compensation(
    out: Out<'_, FfiAudioLatencyCompensationStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let result = read(|mixer| {
            let status = mixer.latency_compensation();
            Ok(FfiAudioLatencyCompensationStatus {
                budget_frames: status.budget_frames,
                required_frames: status.required_frames,
                state: status.state as u8,
            })
        });
        crate::value::write(out, result)
    })
}
