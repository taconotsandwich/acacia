use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions,
    FfiAudioMixMatrix,
};
use acacia_audio_device::AudioState;
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_audio_mixer::state::options::Placement;
#[cfg(feature = "dimension-2d")]
use acacia_scripting_core::FfiVec2;
#[cfg(feature = "dimension-3d")]
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::{
    FfiAudioPlayOptions, marker_positions, resolve_audio_clip_handle, resolve_play_options,
    status_from_audio_error,
};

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
    if out_voice_id.is_null() {
        return report("out_voice_id", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `spatializer_ptr` as `spatializer_len` readable bytes,
    // or a zero length.
    let spatializer = match unsafe { abi::slice(spatializer_ptr, spatializer_len) } {
        Ok(bytes) => bytes,
        Err(err) => return report("spatializer_ptr", err),
    };
    // SAFETY: C# passes the preset's arrays as this export's contract states.
    let preset = match unsafe { super::preset::optional(preset) } {
        Ok(preset) => preset,
        Err(status) => return status,
    };
    // SAFETY: C# passes `markers_ptr` as `markers_len` readable floats, or a
    // zero length.
    let markers = match unsafe { marker_positions(markers_ptr, markers_len) } {
        Ok(markers) => markers,
        Err(status) => return status,
    };
    // SAFETY: C# passes the concurrency groups as this export's contract
    // states.
    let concurrency = match unsafe { super::concurrency::resolve_options(concurrency) } {
        Ok(concurrency) => concurrency,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: C# passes the matrix gains as this export's contract states.
    let mix_matrix = match unsafe { crate::conversions::channels::resolve_matrix(mix_matrix) } {
        Ok(matrix) => matrix,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: C# passes `curve_ptr` as `curve_len` readable points, or a
    // zero length.
    let curve = match unsafe { super::attenuation::curve(curve_ptr, curve_len) } {
        Ok(curve) => curve,
        Err(status) => return status,
    };
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let resolved = match resolve_play_options(
            options,
            spatializer,
            preset,
            markers,
            concurrency,
            mix_matrix,
            ambisonic,
            curve,
            None,
            false,
            &world.resource::<AudioState>().memory(),
        ) {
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

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[allow(clippy::too_many_arguments)]
fn play_spatial_audio_at(
    asset_handle: u64,
    placement: Placement,
    options: In<'_, FfiAudioPlayOptions>,
    spatializer: &[u8],
    preset: Option<super::preset::PresetInput<'_>>,
    markers: &[f32],
    concurrency: acacia_audio_core::ConcurrencyOptions,
    mix_matrix: Option<acacia_audio_core::ChannelMixMatrix>,
    ambisonic: In<'_, FfiAudioAmbisonicOptions>,
    curve: &[FfiAudioAttenuationPoint],
    out_voice_id: Out<'_, u32>,
) -> StatusCode {
    if out_voice_id.is_null() {
        return report("out_voice_id", ArgError::Null { len: None });
    }
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };

    match with_world_mut(|world| {
        let mut resolved = match resolve_play_options(
            options,
            spatializer,
            preset,
            markers,
            concurrency,
            mix_matrix,
            ambisonic,
            curve,
            None,
            true,
            &world.resource::<AudioState>().memory(),
        ) {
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
    // SAFETY: C# passes `spatializer_ptr` as `spatializer_len` readable bytes,
    // or a zero length.
    let spatializer = match unsafe { abi::slice(spatializer_ptr, spatializer_len) } {
        Ok(bytes) => bytes,
        Err(err) => return report("spatializer_ptr", err),
    };
    // SAFETY: C# passes the preset's arrays as this export's contract states.
    let preset = match unsafe { super::preset::optional(preset) } {
        Ok(preset) => preset,
        Err(status) => return status,
    };
    // SAFETY: C# passes `markers_ptr` as `markers_len` readable floats, or a
    // zero length.
    let markers = match unsafe { marker_positions(markers_ptr, markers_len) } {
        Ok(markers) => markers,
        Err(status) => return status,
    };
    // SAFETY: C# passes the concurrency groups as this export's contract
    // states.
    let concurrency = match unsafe { super::concurrency::resolve_options(concurrency) } {
        Ok(concurrency) => concurrency,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: C# passes the matrix gains as this export's contract states.
    let mix_matrix = match unsafe { crate::conversions::channels::resolve_matrix(mix_matrix) } {
        Ok(matrix) => matrix,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: C# passes `curve_ptr` as `curve_len` readable points, or a
    // zero length.
    let curve = match unsafe { super::attenuation::curve(curve_ptr, curve_len) } {
        Ok(curve) => curve,
        Err(status) => return status,
    };
    play_spatial_audio_at(
        asset_handle,
        Placement::At3D(glam::Vec3::new(position.x, position.y, position.z)),
        options,
        spatializer,
        preset,
        markers,
        concurrency,
        mix_matrix,
        ambisonic,
        curve,
        out_voice_id,
    )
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
    // SAFETY: C# passes `spatializer_ptr` as `spatializer_len` readable bytes,
    // or a zero length.
    let spatializer = match unsafe { abi::slice(spatializer_ptr, spatializer_len) } {
        Ok(bytes) => bytes,
        Err(err) => return report("spatializer_ptr", err),
    };
    // SAFETY: C# passes the preset's arrays as this export's contract states.
    let preset = match unsafe { super::preset::optional(preset) } {
        Ok(preset) => preset,
        Err(status) => return status,
    };
    // SAFETY: C# passes `markers_ptr` as `markers_len` readable floats, or a
    // zero length.
    let markers = match unsafe { marker_positions(markers_ptr, markers_len) } {
        Ok(markers) => markers,
        Err(status) => return status,
    };
    // SAFETY: C# passes the concurrency groups as this export's contract
    // states.
    let concurrency = match unsafe { super::concurrency::resolve_options(concurrency) } {
        Ok(concurrency) => concurrency,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: C# passes the matrix gains as this export's contract states.
    let mix_matrix = match unsafe { crate::conversions::channels::resolve_matrix(mix_matrix) } {
        Ok(matrix) => matrix,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: C# passes `curve_ptr` as `curve_len` readable points, or a
    // zero length.
    let curve = match unsafe { super::attenuation::curve(curve_ptr, curve_len) } {
        Ok(curve) => curve,
        Err(status) => return status,
    };
    play_spatial_audio_at(
        asset_handle,
        Placement::At2D(glam::Vec2::new(position.x, position.y)),
        options,
        spatializer,
        preset,
        markers,
        concurrency,
        mix_matrix,
        ambisonic,
        curve,
        out_voice_id,
    )
}
