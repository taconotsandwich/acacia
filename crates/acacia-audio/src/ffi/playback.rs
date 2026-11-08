use crate::AudioState;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::Placement;
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::FfiVec2;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{In, Out, required};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::{
    FfiAudioPlayOptions, resolve_audio_clip_handle, resolve_play_options, status_from_audio_error,
};

/// Play a non-spatial audio asset and return a voice id.
///
/// # Safety
///
/// `options` must be null or hold a `spatializer_name` that is null or
/// readable for `spatializer_length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_play(
    asset_handle: u64,
    options: In<'_, FfiAudioPlayOptions>,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    let out_voice_id = match required(out_voice_id) {
        Ok(out) => out,
        Err(err) => return report("out_voice_id", err),
    };
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        // SAFETY: `options` is this export's argument, whose contract makes any non-null
        // `spatializer_name` readable for `spatializer_length` bytes, as `resolve_play_options` asks.
        let resolved = match unsafe { resolve_play_options(options, None, false) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        match world.resource_mut::<AudioState>().play(&clip, &resolved) {
            Ok(voice_id) => {
                out_voice_id.write(voice_id.0);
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

/// # Safety
///
/// The contract of [`resolve_play_options`] for `options`.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
unsafe fn play_spatial_audio_at(
    asset_handle: u64,
    placement: Placement,
    options: In<'_, FfiAudioPlayOptions>,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    let out_voice_id = match required(out_voice_id) {
        Ok(out) => out,
        Err(err) => return report("out_voice_id", err),
    };
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        // SAFETY: `options` is this function's argument, whose contract is the one
        // `resolve_play_options` asks: a non-null `spatializer_name` is readable for
        // `spatializer_length` bytes.
        let mut resolved = match unsafe { resolve_play_options(options, None, true) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        resolved.placement = Some(placement);
        match world.resource_mut::<AudioState>().play(&clip, &resolved) {
            Ok(voice_id) => {
                out_voice_id.write(voice_id.0);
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
/// `options` must be null or hold a `spatializer_name` that is null or
/// readable for `spatializer_length` bytes.
#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_play_at(
    asset_handle: u64,
    position: FfiVec3,
    options: In<'_, FfiAudioPlayOptions>,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: `options` is this export's argument, whose contract makes any non-null
    // `spatializer_name` readable for `spatializer_length` bytes, as `play_spatial_audio_at` asks.
    unsafe {
        play_spatial_audio_at(
            asset_handle,
            Placement::At3D(glam::Vec3::new(position.x, position.y, position.z)),
            options,
            out_voice_id,
        )
    }
}

/// Play a 2D spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `options` must be null or hold a `spatializer_name` that is null or
/// readable for `spatializer_length` bytes.
#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_play_at_2d(
    asset_handle: u64,
    position: FfiVec2,
    options: In<'_, FfiAudioPlayOptions>,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: `options` is this export's argument, whose contract makes any non-null
    // `spatializer_name` readable for `spatializer_length` bytes, as `play_spatial_audio_at` asks.
    unsafe {
        play_spatial_audio_at(
            asset_handle,
            Placement::At2D(glam::Vec2::new(position.x, position.y)),
            options,
            out_voice_id,
        )
    }
}
