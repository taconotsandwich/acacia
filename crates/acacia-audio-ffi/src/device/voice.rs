use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};

use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_voice::voice::source::VoiceState;

use super::status_from_audio_error;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_tape_speed(voice: u32, speed: f32, seconds: f32, shape: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_tape_speed(
                VoiceId(voice),
                speed,
                crate::conversions::fade::resolve_fade(seconds, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_tape_speed(voice: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| {
        read_voice_value(
            voice,
            |state, voice| state.tape_speed(voice).ok(),
            "clip transport is unavailable",
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_stop(voice_id: u32, fade_ms: u32, shape: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| {
            state.stop(
                VoiceId(voice_id),
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1_000.0, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_pause(voice_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|state| state.pause(VoiceId(voice_id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_resume(voice_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|state| state.resume(VoiceId(voice_id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_key_off(voice_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|state| state.key_off(VoiceId(voice_id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_volume(voice_id: u32, volume: f32, fade_ms: u32, shape: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_volume(
                VoiceId(voice_id),
                volume,
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1_000.0, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_playback_rate(voice_id: u32, playback_rate: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_audio_state_mut(|state| state.set_playback_rate(VoiceId(voice_id), playback_rate))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_pan(voice_id: u32, pan: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| with_audio_state_mut(|state| state.set_pan(VoiceId(voice_id), pan)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_is_finished(voice_id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        with_world(|world| {
            let state = world.resource::<AudioState>();
            let voice_id = VoiceId(voice_id);
            if !state.has_voice(voice_id) {
                2
            } else if state.voice_state(voice_id) == VoiceState::Inactive {
                1
            } else {
                0
            }
        })
        .unwrap_or(2)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_volume(voice_id: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| read_voice_value(voice_id, AudioState::voice_volume, "audio voice not found"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_playback_rate(voice_id: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| {
        read_voice_value(voice_id, AudioState::voice_playback_rate, "audio voice not found")
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_position(voice_id: u32) -> f64 {
    acacia_scripting_core::abi::guard(|| {
        let position = with_world(|world| {
            world
                .resource::<AudioState>()
                .voice_monitor(VoiceId(voice_id))
                .map(|monitor| monitor.position_seconds())
        })
        .flatten();
        position.unwrap_or_else(|| {
            set_last_error("audio voice playback position is unavailable");
            f64::NAN
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_pan(voice_id: u32) -> f32 {
    acacia_scripting_core::abi::guard(|| read_voice_value(voice_id, AudioState::voice_pan, "audio voice not found"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_state(voice_id: u32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        with_world(|world| {
            let state = world.resource::<AudioState>();
            let voice_id = VoiceId(voice_id);
            if !state.has_voice(voice_id) {
                return 0;
            }
            match state.voice_state(voice_id) {
                VoiceState::Playing => 1,
                VoiceState::Paused => 2,
                VoiceState::Stopping => 3,
                VoiceState::Virtualized => 4,
                VoiceState::Inactive => 5,
            }
        })
        .unwrap_or(0)
    })
}

pub fn with_audio_state_mut(
    update: impl FnOnce(&mut AudioState) -> Result<(), acacia_audio_core::AudioError>,
) -> StatusCode {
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

fn read_voice_value(voice_id: u32, read: impl FnOnce(&AudioState, VoiceId) -> Option<f32>, missing_error: &str) -> f32 {
    match with_world(|world| read(&world.resource::<AudioState>(), VoiceId(voice_id))) {
        Some(Some(value)) => value,
        Some(None) => {
            set_last_error(missing_error);
            f32::NAN
        }
        None => {
            set_last_error("no world pointer set");
            f32::NAN
        }
    }
}
