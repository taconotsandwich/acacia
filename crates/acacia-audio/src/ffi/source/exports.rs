use crate::AudioState;
use acacia_scripting_core::abi::{In, Out};
use acacia_scripting_core::{FfiAudioSource, FfiEntity, StatusCode};

use crate::ffi::FfiAudioPlayOptions;

#[cfg(feature = "dimension-2d")]
use super::AudioSource2DDomain;
#[cfg(feature = "dimension-3d")]
use super::AudioSource3DDomain;
use super::{
    audio_source_add, audio_source_clear_sound, audio_source_get, audio_source_has_sound,
    audio_source_play, audio_source_set, audio_source_set_sound, audio_source_stop_all,
    update_all_source_voices,
};

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_add(entity: FfiEntity) -> StatusCode {
    audio_source_add::<AudioSource3DDomain>(entity)
}

/// # Safety
///
/// `options` must be null or hold a `spatializer_name` that is null or
/// readable for `spatializer_length` bytes.
#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source3d_play(
    entity: FfiEntity,
    asset_handle: u64,
    options: In<'_, FfiAudioPlayOptions>,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: `options` is this export's argument, whose contract makes any non-null
    // `spatializer_name` readable for `spatializer_length` bytes, as `audio_source_play` asks.
    unsafe { audio_source_play::<AudioSource3DDomain>(entity, asset_handle, options, out_voice_id) }
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_set_sound(
    entity: FfiEntity,
    asset_handle: u64,
) -> StatusCode {
    audio_source_set_sound::<AudioSource3DDomain>(entity, asset_handle)
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_clear_sound(entity: FfiEntity) -> StatusCode {
    audio_source_clear_sound::<AudioSource3DDomain>(entity)
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_has_sound(entity: FfiEntity) -> u8 {
    audio_source_has_sound::<AudioSource3DDomain>(entity)
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_pause_all(entity: FfiEntity) -> StatusCode {
    update_all_source_voices::<AudioSource3DDomain>(
        entity,
        |state| {
            !matches!(
                state,
                crate::VoiceState::Paused | crate::VoiceState::Inactive
            )
        },
        AudioState::pause,
    )
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_resume_all(entity: FfiEntity) -> StatusCode {
    update_all_source_voices::<AudioSource3DDomain>(
        entity,
        |state| state == crate::VoiceState::Paused,
        AudioState::resume,
    )
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_get(
    entity: FfiEntity,
    out: Out<'_, FfiAudioSource>,
) -> StatusCode {
    audio_source_get::<AudioSource3DDomain>(entity, out)
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_set(
    entity: FfiEntity,
    data: In<'_, FfiAudioSource>,
) -> StatusCode {
    audio_source_set::<AudioSource3DDomain>(entity, data)
}

#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    audio_source_stop_all::<AudioSource3DDomain>(entity, fade_ms)
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_add(entity: FfiEntity) -> StatusCode {
    audio_source_add::<AudioSource2DDomain>(entity)
}

/// # Safety
///
/// `options` must be null or hold a `spatializer_name` that is null or
/// readable for `spatializer_length` bytes.
#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_source2d_play(
    entity: FfiEntity,
    asset_handle: u64,
    options: In<'_, FfiAudioPlayOptions>,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: `options` is this export's argument, whose contract makes any non-null
    // `spatializer_name` readable for `spatializer_length` bytes, as `audio_source_play` asks.
    unsafe { audio_source_play::<AudioSource2DDomain>(entity, asset_handle, options, out_voice_id) }
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_set_sound(
    entity: FfiEntity,
    asset_handle: u64,
) -> StatusCode {
    audio_source_set_sound::<AudioSource2DDomain>(entity, asset_handle)
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_clear_sound(entity: FfiEntity) -> StatusCode {
    audio_source_clear_sound::<AudioSource2DDomain>(entity)
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_has_sound(entity: FfiEntity) -> u8 {
    audio_source_has_sound::<AudioSource2DDomain>(entity)
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_pause_all(entity: FfiEntity) -> StatusCode {
    update_all_source_voices::<AudioSource2DDomain>(
        entity,
        |state| {
            !matches!(
                state,
                crate::VoiceState::Paused | crate::VoiceState::Inactive
            )
        },
        AudioState::pause,
    )
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_resume_all(entity: FfiEntity) -> StatusCode {
    update_all_source_voices::<AudioSource2DDomain>(
        entity,
        |state| state == crate::VoiceState::Paused,
        AudioState::resume,
    )
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_get(
    entity: FfiEntity,
    out: Out<'_, FfiAudioSource>,
) -> StatusCode {
    audio_source_get::<AudioSource2DDomain>(entity, out)
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_set(
    entity: FfiEntity,
    data: In<'_, FfiAudioSource>,
) -> StatusCode {
    audio_source_set::<AudioSource2DDomain>(entity, data)
}

#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    audio_source_stop_all::<AudioSource2DDomain>(entity, fade_ms)
}
