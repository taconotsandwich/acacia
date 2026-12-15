use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions, FfiAudioMixMatrix,
};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::state::options::AudioPlacement;
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::FfiVec2;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, In, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::options::FfiAudioPlayOptions;
use super::playback_common::Playback;
use super::{resolve_audio_clip_handle, status_from_audio_error};

/// # Safety
///
/// The slice and nested array contracts documented on [`acacia_audio_play`].
unsafe fn play_with_placement(
    asset_handle: u64,
    placement: Option<AudioPlacement>,
    playback: Playback<'_>,
    check_out_first: bool,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    if check_out_first && out_voice_id.is_null() {
        return report("out_voice_id", ArgError::Null { len: None });
    }
    // SAFETY: caller upholds the pointer contracts for `playback`.
    let prepared = match unsafe { playback.prepare() } {
        Ok(prepared) => prepared,
        Err(status) => return status,
    };
    if !check_out_first && out_voice_id.is_null() {
        return report("out_voice_id", ArgError::Null { len: None });
    }
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };
    let mut prepared = Some(prepared);
    match with_world_mut(|world| {
        let resolved = match prepared
            .take()
            .expect("playback prepared once")
            .into_options(placement, &world.resource::<AudioState>().memory())
        {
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

/// Play a non-spatial audio asset and return a voice id.
///
/// # Safety
///
/// `spatializer_ptr` points to `spatializer_len` readable bytes, or
/// `spatializer_len` is 0. A non-null `preset` has nested arrays that are null
/// or point to readable storage for their declared counts. `markers_ptr`
/// points to `markers_len` readable floats, or `markers_len` is 0.
/// A non-null `concurrency` has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
/// A non-null `mix_matrix` has gains that are null or point to
/// `gain_count` readable floats.
/// `curve_ptr` points to `curve_len` readable attenuation points, or
/// `curve_len` is 0.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play(
    asset_handle: u64,
    options: In<'_, FfiAudioPlayOptions>,
    spatializer_ptr: *const u8,
    spatializer_len: u32,
    preset: In<'_, FfiAudioPreset>,
    markers_ptr: *const f32,
    markers_len: u32,
    concurrency: In<'_, FfiAudioConcurrencyOptions>,
    mix_matrix: In<'_, FfiAudioMixMatrix>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    let playback = Playback {
        options,
        spatializer_ptr,
        spatializer_len,
        preset,
        markers_ptr,
        markers_len,
        concurrency,
        mix_matrix,
        ambisonic,
        curve_ptr,
        curve_len,
    };
    // SAFETY: this export's contract is the contract of `play_with_placement`.
    unsafe { play_with_placement(asset_handle, None, playback, true, out_voice_id) }
}

/// Play a spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `spatializer_ptr` points to `spatializer_len` readable bytes, or
/// `spatializer_len` is 0. A non-null `preset` has nested arrays that are null
/// or point to readable storage for their declared counts. `markers_ptr`
/// points to `markers_len` readable floats, or `markers_len` is 0.
/// A non-null `concurrency` has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
/// A non-null `mix_matrix` has gains that are null or point to
/// `gain_count` readable floats.
/// `curve_ptr` points to `curve_len` readable attenuation points, or
/// `curve_len` is 0.
#[cfg(feature = "dimension-3d")]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play_at(
    asset_handle: u64,
    position: FfiVec3,
    options: In<'_, FfiAudioPlayOptions>,
    spatializer_ptr: *const u8,
    spatializer_len: u32,
    preset: In<'_, FfiAudioPreset>,
    markers_ptr: *const f32,
    markers_len: u32,
    concurrency: In<'_, FfiAudioConcurrencyOptions>,
    mix_matrix: In<'_, FfiAudioMixMatrix>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    let playback = Playback {
        options,
        spatializer_ptr,
        spatializer_len,
        preset,
        markers_ptr,
        markers_len,
        concurrency,
        mix_matrix,
        ambisonic,
        curve_ptr,
        curve_len,
    };
    // SAFETY: this export's contract is the contract of `play_with_placement`.
    unsafe {
        play_with_placement(
            asset_handle,
            Some(AudioPlacement::At3D(glam::Vec3::new(
                position.x, position.y, position.z,
            ))),
            playback,
            false,
            out_voice_id,
        )
    }
}

/// Play a 2D spatial audio asset at a world position and return a voice id.
///
/// # Safety
///
/// `spatializer_ptr` points to `spatializer_len` readable bytes, or
/// `spatializer_len` is 0. A non-null `preset` has nested arrays that are null
/// or point to readable storage for their declared counts. `markers_ptr`
/// points to `markers_len` readable floats, or `markers_len` is 0.
/// A non-null `concurrency` has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
/// A non-null `mix_matrix` has gains that are null or point to
/// `gain_count` readable floats.
/// `curve_ptr` points to `curve_len` readable attenuation points, or
/// `curve_len` is 0.
#[cfg(feature = "dimension-2d")]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play_at_2d(
    asset_handle: u64,
    position: FfiVec2,
    options: In<'_, FfiAudioPlayOptions>,
    spatializer_ptr: *const u8,
    spatializer_len: u32,
    preset: In<'_, FfiAudioPreset>,
    markers_ptr: *const f32,
    markers_len: u32,
    concurrency: In<'_, FfiAudioConcurrencyOptions>,
    mix_matrix: In<'_, FfiAudioMixMatrix>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    let playback = Playback {
        options,
        spatializer_ptr,
        spatializer_len,
        preset,
        markers_ptr,
        markers_len,
        concurrency,
        mix_matrix,
        ambisonic,
        curve_ptr,
        curve_len,
    };
    // SAFETY: this export's contract is the contract of `play_with_placement`.
    unsafe {
        play_with_placement(
            asset_handle,
            Some(AudioPlacement::At2D(glam::Vec2::new(position.x, position.y))),
            playback,
            false,
            out_voice_id,
        )
    }
}
