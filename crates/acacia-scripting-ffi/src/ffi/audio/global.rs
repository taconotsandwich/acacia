use acacia_audio::{AudioCommand, AudioConfig, AudioMixerState, AudioState, DspClock};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use super::FFI_ERROR_BOOL;

/// Get the master volume (0.0 to 1.0).
#[no_mangle]
pub extern "C" fn acacia_audio_get_master_volume() -> f32 {
    match read_resource_optional::<AudioMixerState, _>(|mixer| mixer.master_volume) {
        Some(Some(volume)) => volume,
        Some(None) => {
            set_last_error("AudioMixerState resource not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Set the master volume.
#[no_mangle]
pub extern "C" fn acacia_audio_set_master_volume(volume: f32) -> StatusCode {
    if !volume.is_finite() || !(0.0..=1.0).contains(&volume) {
        set_last_error("master volume must be finite and in the range 0..=1");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetMasterVolume { volume })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        world.resource_mut::<AudioMixerState>().master_volume = volume;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Check if the audio DSP clock is paused.
#[no_mangle]
pub extern "C" fn acacia_audio_get_paused() -> u8 {
    match read_resource_optional::<DspClock, _>(|clock| if clock.is_paused() { 1u8 } else { 0u8 }) {
        Some(Some(paused)) => paused,
        Some(None) => {
            set_last_error("DspClock resource not found");
            FFI_ERROR_BOOL
        }
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

/// Pause or resume the audio DSP clock.
#[no_mangle]
pub extern "C" fn acacia_audio_set_paused(paused: u8) -> StatusCode {
    if paused > 1 {
        set_last_error("paused must be 0 or 1");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let is_paused = paused != 0;
        let state = world.resource_mut::<AudioState>();
        if state
            .command_tx
            .send(AudioCommand::SetDspClockPause { paused: is_paused })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        world.resource::<DspClock>().set_paused(is_paused);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the speed of sound in m/s.
#[no_mangle]
pub extern "C" fn acacia_audio_get_speed_of_sound() -> f32 {
    match read_resource_optional::<AudioConfig, _>(|config| config.speed_of_sound) {
        Some(Some(speed)) => speed,
        Some(None) => {
            set_last_error("AudioConfig resource not found");
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}

/// Set the speed of sound.
#[no_mangle]
pub extern "C" fn acacia_audio_set_speed_of_sound(speed: f32) -> StatusCode {
    if !speed.is_finite() || speed <= 0.0 {
        set_last_error("speed of sound must be positive and finite");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        // Persist on the config (read back by get_speed_of_sound and settings)
        // and forward to the running mixer so the doppler shift uses the value.
        world.resource_mut::<AudioConfig>().speed_of_sound = speed;
        if world
            .resource::<AudioState>()
            .command_tx
            .send(AudioCommand::SetSpeedOfSound { speed })
            .is_err()
        {
            set_last_error("audio command channel closed");
            return StatusCode::InternalError;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the current DSP time in seconds.
#[no_mangle]
pub extern "C" fn acacia_audio_get_dsp_time() -> f64 {
    match read_resource_optional::<DspClock, _>(DspClock::current_seconds) {
        Some(Some(time)) => time,
        Some(None) => {
            set_last_error("DspClock resource not found");
            f64::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f64::NAN
        }
    }
}
