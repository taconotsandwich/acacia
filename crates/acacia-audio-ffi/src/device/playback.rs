use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions, FfiAudioMixMatrix,
};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioClip, AudioError, AudioVoiceId};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::schema::output::AmbisonicOrder;
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::options::{FfiAudioPlayOptions, ResolvedPlayOptions};
use super::playback_common::Playback;
use super::{resolve_audio_clip_handle, status_from_audio_error};

/// # Safety
///
/// Caller upholds the pointer contracts for `playback`.
unsafe fn play_with(
    asset_handle: u64,
    playback: Playback<'_>,
    out_voice_id: Out<'_, u32>,
    start: impl FnOnce(&mut AudioState, &AudioClip, &ResolvedPlayOptions) -> Result<AudioVoiceId, AudioError>,
) -> StatusCode {
    if out_voice_id.is_null() {
        return report("out_voice_id", ArgError::Null { len: None });
    }
    // SAFETY: caller upholds the pointer contracts for `playback`.
    let prepared = match unsafe { playback.prepare() } {
        Ok(prepared) => prepared,
        Err(status) => return status,
    };
    let clip = match resolve_audio_clip_handle(asset_handle) {
        Ok(clip) => clip,
        Err(status) => return status,
    };
    let placement = match prepared.resolve_placement() {
        Ok(placement) => placement,
        Err(status) => return status,
    };
    let mut prepared = Some(prepared);
    let mut start = Some(start);
    match with_world_mut(|world| {
        let resolved = match prepared.take().expect("playback prepared once").into_options(
            placement,
            &acacia_audio_device::AudioState::of(&world.resource::<acacia_audio_device::Audio>()).memory(),
        ) {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
        let start = start.take().expect("start closure called once");
        match start(
            acacia_audio_device::AudioState::of_mut(&mut world.resource_mut::<acacia_audio_device::Audio>()),
            &clip,
            &resolved,
        ) {
            Ok(voice_id) => {
                out_voice_id.write(voice_id.raw());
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

/// Play an audio asset with optional spatial placement in `options` and return a voice id.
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
    acacia_ffi_abi::guard(|| {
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
        // SAFETY: caller upholds the pointer contracts for `playback`.
        unsafe { play_with(asset_handle, playback, out_voice_id, AudioState::play) }
    })
}

/// Play an ACN/SN3D soundfield clip of `order` (1 to 5), decoded to the mix
/// layout, and return a voice id.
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
pub unsafe extern "C" fn acacia_audio_play_soundfield(
    asset_handle: u64,
    order: u8,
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
    acacia_ffi_abi::guard(|| {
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
        // SAFETY: caller upholds the pointer contracts for `playback`.
        unsafe {
            play_with(asset_handle, playback, out_voice_id, |audio, clip, resolved| {
                audio.play_soundfield(clip, AmbisonicOrder::new(order)?, resolved)
            })
        }
    })
}

/// Rotate a playing ACN/SN3D soundfield voice of `order` (1 to 5) by a finite,
/// nonzero quaternion in Ambisonics axes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_rotate_soundfield(voice: u32, order: u8, x: f32, y: f32, z: f32, w: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::voice::with_audio_state_mut(|audio| {
            audio.rotate_soundfield(
                AudioVoiceId::from_raw(voice),
                AmbisonicOrder::new(order)?,
                glam::Quat::from_xyzw(x, y, z, w),
            )
        })
    })
}
