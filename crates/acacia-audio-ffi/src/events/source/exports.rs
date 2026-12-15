use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions, FfiAudioMixMatrix, FfiAudioSource,
};
use acacia_audio_device::AudioState;
use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::device::options::FfiAudioPlayOptions;
use crate::events::status_from_audio_error;

#[cfg(feature = "dimension-2d")]
use super::AudioSource2DDomain;
#[cfg(feature = "dimension-3d")]
use super::AudioSource3DDomain;
use super::{
    audio_source_add, audio_source_clear_sound, audio_source_get, audio_source_has_sound, audio_source_play,
    audio_source_set, audio_source_set_sound, audio_source_stop_all, update_all_source_voices,
};

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_add(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_add::<AudioSource3DDomain>(entity))
}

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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_source3d_play(
    entity: FfiEntity,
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `spatializer_ptr` as `spatializer_len` readable bytes,
        // or a zero length.
        let spatializer = match unsafe { abi::slice(spatializer_ptr, spatializer_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("spatializer_ptr", err),
        };
        // SAFETY: C# passes the preset's arrays as this export's contract states.
        let preset = match unsafe { crate::device::preset::optional(preset) } {
            Ok(preset) => preset,
            Err(status) => return status,
        };
        // SAFETY: C# passes `markers_ptr` as `markers_len` readable floats, or a
        // zero length.
        let markers = match unsafe { crate::device::options::marker_positions(markers_ptr, markers_len) } {
            Ok(markers) => markers,
            Err(status) => return status,
        };
        // SAFETY: C# passes the concurrency groups as this export's contract
        // states.
        let concurrency = match unsafe { crate::device::concurrency::resolve_options(concurrency) } {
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
        let curve = match unsafe { crate::device::attenuation::curve(curve_ptr, curve_len) } {
            Ok(curve) => curve,
            Err(status) => return status,
        };
        audio_source_play::<AudioSource3DDomain>(
            entity,
            asset_handle,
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
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_set_sound(entity: FfiEntity, asset_handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_set_sound::<AudioSource3DDomain>(entity, asset_handle))
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_clear_sound(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_clear_sound::<AudioSource3DDomain>(entity))
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_has_sound(entity: FfiEntity) -> u8 {
    acacia_scripting_core::abi::guard(|| audio_source_has_sound::<AudioSource3DDomain>(entity))
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_pause_all(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        update_all_source_voices::<AudioSource3DDomain>(
            entity,
            |state| {
                !matches!(
                    state,
                    acacia_audio_voice::voice::source::VoiceState::Paused
                        | acacia_audio_voice::voice::source::VoiceState::Inactive
                )
            },
            AudioState::pause,
        )
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_resume_all(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        update_all_source_voices::<AudioSource3DDomain>(
            entity,
            |state| state == acacia_audio_voice::voice::source::VoiceState::Paused,
            AudioState::resume,
        )
    })
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_get(entity: FfiEntity, out: Out<'_, FfiAudioSource>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_get::<AudioSource3DDomain>(entity, out))
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_set(entity: FfiEntity, data: In<'_, FfiAudioSource>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_set::<AudioSource3DDomain>(entity, data))
}

#[cfg(feature = "dimension-3d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source3d_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_stop_all::<AudioSource3DDomain>(entity, fade_ms))
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_add(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_add::<AudioSource2DDomain>(entity))
}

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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_source2d_play(
    entity: FfiEntity,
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `spatializer_ptr` as `spatializer_len` readable bytes,
        // or a zero length.
        let spatializer = match unsafe { abi::slice(spatializer_ptr, spatializer_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("spatializer_ptr", err),
        };
        // SAFETY: C# passes the preset's arrays as this export's contract states.
        let preset = match unsafe { crate::device::preset::optional(preset) } {
            Ok(preset) => preset,
            Err(status) => return status,
        };
        // SAFETY: C# passes `markers_ptr` as `markers_len` readable floats, or a
        // zero length.
        let markers = match unsafe { crate::device::options::marker_positions(markers_ptr, markers_len) } {
            Ok(markers) => markers,
            Err(status) => return status,
        };
        // SAFETY: C# passes the concurrency groups as this export's contract
        // states.
        let concurrency = match unsafe { crate::device::concurrency::resolve_options(concurrency) } {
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
        let curve = match unsafe { crate::device::attenuation::curve(curve_ptr, curve_len) } {
            Ok(curve) => curve,
            Err(status) => return status,
        };
        audio_source_play::<AudioSource2DDomain>(
            entity,
            asset_handle,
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
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_set_sound(entity: FfiEntity, asset_handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_set_sound::<AudioSource2DDomain>(entity, asset_handle))
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_clear_sound(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_clear_sound::<AudioSource2DDomain>(entity))
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_has_sound(entity: FfiEntity) -> u8 {
    acacia_scripting_core::abi::guard(|| audio_source_has_sound::<AudioSource2DDomain>(entity))
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_pause_all(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        update_all_source_voices::<AudioSource2DDomain>(
            entity,
            |state| {
                !matches!(
                    state,
                    acacia_audio_voice::voice::source::VoiceState::Paused
                        | acacia_audio_voice::voice::source::VoiceState::Inactive
                )
            },
            AudioState::pause,
        )
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_resume_all(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        update_all_source_voices::<AudioSource2DDomain>(
            entity,
            |state| state == acacia_audio_voice::voice::source::VoiceState::Paused,
            AudioState::resume,
        )
    })
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_get(entity: FfiEntity, out: Out<'_, FfiAudioSource>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_get::<AudioSource2DDomain>(entity, out))
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_set(entity: FfiEntity, data: In<'_, FfiAudioSource>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_set::<AudioSource2DDomain>(entity, data))
}

#[cfg(feature = "dimension-2d")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source2d_stop_all(entity: FfiEntity, fade_ms: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| audio_source_stop_all::<AudioSource2DDomain>(entity, fade_ms))
}
