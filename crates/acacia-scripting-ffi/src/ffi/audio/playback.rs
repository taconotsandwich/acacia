use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
#[cfg(feature = "internal-core2d")]
use acacia_scripting_core::FfiVec2;
#[cfg(feature = "internal-core3d")]
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::StatusCode;
#[cfg(any(feature = "internal-core2d", feature = "internal-core3d"))]
use glam::Vec3;

use super::{
    play_resolved_voice, resolve_audio_clip_handle, resolve_play_options, FfiAudioPlayOptions,
};

/// Play a non-spatial audio asset and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[no_mangle]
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
        let resolved = unsafe { resolve_play_options(options, None, false) };
        match play_resolved_voice(world, clip, resolved, None, None) {
            Ok(voice_id) => {
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
            Err(status) => status,
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(any(feature = "internal-core2d", feature = "internal-core3d"))]
fn play_spatial_audio_at(
    asset_handle: u64,
    position: Vec3,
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
        let resolved = unsafe { resolve_play_options(options, None, true) };
        match play_resolved_voice(world, clip, resolved, Some(position), None) {
            Ok(voice_id) => {
                unsafe { *out_voice_id = voice_id.0 };
                StatusCode::Ok
            }
            Err(status) => status,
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
#[cfg(feature = "internal-core3d")]
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_play_at(
    asset_handle: u64,
    position: FfiVec3,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    let pos = Vec3::new(position.x, position.y, position.z);
    play_spatial_audio_at(asset_handle, pos, options, out_voice_id)
}

/// Play a 2D spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `asset_handle` must be a loaded AudioClipAsset handle.
/// `options` may be null or point to `FfiAudioPlayOptions`.
/// `out_voice_id` must point to a writable `u32`.
#[cfg(feature = "internal-core2d")]
#[no_mangle]
pub unsafe extern "C" fn acacia_audio_play_at_2d(
    asset_handle: u64,
    position: FfiVec2,
    options: *const FfiAudioPlayOptions,
    out_voice_id: *mut u32,
) -> StatusCode {
    let pos = Vec3::new(position.x, position.y, 0.0);
    play_spatial_audio_at(asset_handle, pos, options, out_voice_id)
}
