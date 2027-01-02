use acacia_audio_core::engine::RawId as _;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};

use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_voice::voice::source::AudioPlaybackState;

use super::status_from_audio_error;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_tape_speed(voice: u32, speed: f32, seconds: f32, shape: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_tape_speed(
                AudioVoiceId::from_raw(voice),
                speed,
                crate::conversions::fade::resolve_fade(seconds, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_tape_speed(voice: u32) -> f32 {
    acacia_ffi_abi::guard(|| {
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
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            state.stop(
                AudioVoiceId::from_raw(voice_id),
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1_000.0, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_pause(voice_id: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_audio_state_mut(|state| state.pause(AudioVoiceId::from_raw(voice_id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_resume(voice_id: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_audio_state_mut(|state| state.resume(AudioVoiceId::from_raw(voice_id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_key_off(voice_id: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_audio_state_mut(|state| state.key_off(AudioVoiceId::from_raw(voice_id))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_volume(voice_id: u32, volume: f32, fade_ms: u32, shape: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| {
            state.set_volume(
                AudioVoiceId::from_raw(voice_id),
                volume,
                crate::conversions::fade::resolve_fade(fade_ms as f32 / 1_000.0, shape)?,
            )
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_playback_rate(voice_id: u32, playback_rate: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        with_audio_state_mut(|state| state.set_playback_rate(AudioVoiceId::from_raw(voice_id), playback_rate))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_pan(voice_id: u32, pan: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| with_audio_state_mut(|state| state.set_pan(AudioVoiceId::from_raw(voice_id), pan)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_is_finished(voice_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let audio = world.resource::<acacia_audio_device::Audio>();
            let state = acacia_audio_device::AudioState::of(&audio);
            let voice_id = AudioVoiceId::from_raw(voice_id);
            if !state.has_voice(voice_id) {
                2
            } else if state.voice_state(voice_id) == AudioPlaybackState::Invalid {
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
    acacia_ffi_abi::guard(|| read_voice_value(voice_id, AudioState::voice_volume, "audio voice not found"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_playback_rate(voice_id: u32) -> f32 {
    acacia_ffi_abi::guard(|| read_voice_value(voice_id, AudioState::voice_playback_rate, "audio voice not found"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_position(voice_id: u32) -> f64 {
    acacia_ffi_abi::guard(|| {
        let position = with_world(|world| {
            AudioState::of(&world.resource::<acacia_audio_device::Audio>())
                .voice_monitor(AudioVoiceId::from_raw(voice_id))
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
    acacia_ffi_abi::guard(|| read_voice_value(voice_id, AudioState::voice_pan, "audio voice not found"))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_state(voice_id: u32) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let audio = world.resource::<acacia_audio_device::Audio>();
            let state = acacia_audio_device::AudioState::of(&audio);
            let voice_id = AudioVoiceId::from_raw(voice_id);
            if !state.has_voice(voice_id) {
                return 0;
            }
            match state.voice_state(voice_id) {
                AudioPlaybackState::Invalid => 0,
                AudioPlaybackState::Playing => 1,
                AudioPlaybackState::Paused => 2,
                AudioPlaybackState::Stopping => 3,
                AudioPlaybackState::Virtualized => 4,
            }
        })
        .unwrap_or(0)
    })
}

pub fn with_audio_state_mut(
    update: impl FnOnce(&mut AudioState) -> Result<(), acacia_audio_core::AudioError>,
) -> StatusCode {
    match with_world_mut(|world| {
        match update(acacia_audio_device::AudioState::of_mut(
            &mut world.resource_mut::<acacia_audio_device::Audio>(),
        )) {
            Ok(()) => StatusCode::Ok,
            Err(error) => status_from_audio_error(error),
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn read_voice_value(
    voice_id: u32,
    read: impl FnOnce(&AudioState, AudioVoiceId) -> Option<f32>,
    missing_error: &str,
) -> f32 {
    match with_world(|world| {
        read(
            acacia_audio_device::AudioState::of(&world.resource::<acacia_audio_device::Audio>()),
            AudioVoiceId::from_raw(voice_id),
        )
    }) {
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
