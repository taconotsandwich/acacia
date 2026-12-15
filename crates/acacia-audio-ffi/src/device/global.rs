use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};

use acacia_audio_clock::AudioClock;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::config::AudioConfig;

use super::{FFI_ERROR_BOOL, status_from_audio_error};
use crate::value;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_master_volume() -> f32 {
    acacia_scripting_core::abi::guard(
        || match read_resource_optional::<AudioState, _>(AudioState::master_volume) {
            Some(Some(volume)) => volume,
            Some(None) => {
                set_last_error("AudioState resource not found");
                f32::NAN
            }
            None => {
                set_last_error("no world pointer set");
                f32::NAN
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_master_volume(volume: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_state_update(|state| state.set_master_volume(volume)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_paused() -> u8 {
    acacia_scripting_core::abi::guard(|| {
        match read_resource_optional::<AudioState, _>(|state| u8::from(state.paused())) {
            Some(Some(paused)) => paused,
            Some(None) => {
                set_last_error("AudioState resource not found");
                FFI_ERROR_BOOL
            }
            None => {
                set_last_error("no world pointer set");
                FFI_ERROR_BOOL
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_paused(paused: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if paused > 1 {
            set_last_error("paused must be 0 or 1");
            return StatusCode::InvalidArgument;
        }
        with_state_update(|state| state.set_paused(paused != 0))
    })
}

/// Select the spatializer new spatial voices use when they name none, or
/// clear the selection when `length` is 0.
///
/// # Safety
/// `name` must be null or point to `length` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_set_default_spatializer(name: *const u8, length: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `name` as null or readable for `length`
        // bytes, as this export's contract states.
        let name = match value::optional_name("name", unsafe { abi::utf8(name, length) }) {
            Ok(name) => name,
            Err(status) => return status,
        };
        with_state_update(|state| state.set_default_spatializer(name))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_speed_of_sound() -> f32 {
    acacia_scripting_core::abi::guard(
        || match read_resource_optional::<AudioState, _>(AudioState::speed_of_sound) {
            Some(Some(speed)) => speed,
            Some(None) => {
                set_last_error("AudioState resource not found");
                f32::NAN
            }
            None => {
                set_last_error("no world pointer set");
                f32::NAN
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_set_speed_of_sound(speed: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match with_world_mut(|world| {
            if let Err(error) = world.resource_mut::<AudioState>().set_speed_of_sound(speed) {
                return status_from_audio_error(error);
            }
            world.resource_mut::<AudioConfig>().speed_of_sound = speed;
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_get_dsp_time() -> f64 {
    acacia_scripting_core::abi::guard(|| {
        match read_resource_optional::<AudioClock, _>(|clock| clock.0.current_seconds()) {
            Some(Some(time)) => time,
            Some(None) => {
                set_last_error("AudioClock resource not found");
                f64::NAN
            }
            None => {
                set_last_error("no world pointer set");
                f64::NAN
            }
        }
    })
}

fn with_state_update(update: impl FnOnce(&mut AudioState) -> Result<(), acacia_audio_core::AudioError>) -> StatusCode {
    match with_world_mut(|world| match update(world.resource_mut::<AudioState>()) {
        Ok(()) => StatusCode::Ok,
        Err(error) => status_from_audio_error(error),
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
