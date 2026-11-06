use crate::AudioState;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::Placement;
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::FfiVec2;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::{
    FfiAudioPlayOptions, resolve_audio_clip_handle, resolve_play_options, status_from_audio_error,
};

/// Play a non-spatial audio asset and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_play(
    asset_handle: u64,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    if out_voice_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let resolved = match unsafe { resolve_play_options(options, None, false) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        match world.resource_mut::<AudioState>().play(&clip, &resolved) {
            Ok(voice_id) => {
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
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

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
fn play_spatial_audio_at(
    asset_handle: u64,
    placement: Placement,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    if out_voice_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let mut resolved = match unsafe { resolve_play_options(options, None, true) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        resolved.placement = Some(placement);
        match world.resource_mut::<AudioState>().play(&clip, &resolved) {
            Ok(voice_id) => {
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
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

/// Play a spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_play_at(
    asset_handle: u64,
    position: FfiVec3,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    play_spatial_audio_at(
        asset_handle,
        Placement::At3D(glam::Vec3::new(position.x, position.y, position.z)),
        options,
        out_voice_id,
    )
}

/// Play a 2D spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_play_at_2d(
    asset_handle: u64,
    position: FfiVec2,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    play_spatial_audio_at(
        asset_handle,
        Placement::At2D(glam::Vec2::new(position.x, position.y)),
        options,
        out_voice_id,
    )
}
