use crate::device::types::FfiAudioPreset;
use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions,
    FfiAudioMixMatrix, FfiAudioOscillatorOptions, StatusCode,
};

use super::{FfiAudioPlayOptions, status_from_audio_error};
use acacia_audio_core::VoiceId;
use acacia_audio_core::ffi::value;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_voice::voice::oscillator::OscillatorOptions;
pub(crate) fn resolve(
    options: In<'_, FfiAudioOscillatorOptions>,
) -> Result<OscillatorOptions, StatusCode> {
    let options = abi::required(options).map_err(|err| report("oscillator", err))?;
    Ok(OscillatorOptions {
        waveform: super::clip::resolve_waveform(options.waveform)?,
        frequency: options.frequency,
        noise_seed: options.noise_seed,
    })
}

/// The voice settings every oscillator play export passes beside its
/// generator: play options, spatializer name bytes, an optional preset and
/// marker positions.
struct Playback<'a> {
    options: In<'a, FfiAudioPlayOptions>,
    spatializer_ptr: *const u8,
    spatializer_len: u32,
    preset: In<'a, FfiAudioPreset>,
    markers_ptr: *const f32,
    markers_len: u32,
    concurrency: In<'a, FfiAudioConcurrencyOptions>,
    mix_matrix: In<'a, FfiAudioMixMatrix>,
    ambisonic: In<'a, FfiAudioAmbisonicOptions>,
    curve_ptr: *const FfiAudioAttenuationPoint,
    curve_len: u32,
}

/// # Safety
///
/// `playback.spatializer_ptr` points to `spatializer_len` readable bytes, or
/// `spatializer_len` is 0. A non-null preset has nested arrays that are null
/// or point to readable storage for their declared counts. `markers_ptr`
/// points to `markers_len` readable floats, or `markers_len` is 0.
/// A non-null concurrency has a group array that is null or points to
/// `group_count` readable groups, each naming `length` readable bytes.
/// A non-null `mix_matrix` has gains that are null or point to
/// `gain_count` readable floats.
/// `curve_ptr` points to `curve_len` readable attenuation points, or
/// `curve_len` is 0.
unsafe fn play(
    oscillator: In<'_, FfiAudioOscillatorOptions>,
    playback: Playback<'_>,
    placement: Option<Placement>,
    out: Out<'_, u32>,
) -> StatusCode {
    let oscillator = match resolve(oscillator) {
        Ok(options) => options,
        Err(status) => return status,
    };
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    // SAFETY: the caller passes `spatializer_ptr` as `spatializer_len`
    // readable bytes, or a zero length.
    let spatializer =
        match unsafe { abi::slice(playback.spatializer_ptr, playback.spatializer_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("spatializer_ptr", err),
        };
    // SAFETY: the caller passes the preset's arrays as this function's
    // contract states.
    let preset = match unsafe { super::preset::optional(playback.preset) } {
        Ok(preset) => preset,
        Err(status) => return status,
    };
    // SAFETY: the caller passes `markers_ptr` as `markers_len` readable
    // floats, or a zero length.
    let markers =
        match unsafe { super::marker_positions(playback.markers_ptr, playback.markers_len) } {
            Ok(markers) => markers,
            Err(status) => return status,
        };
    // SAFETY: the caller passes the concurrency groups as this function's
    // contract states.
    let concurrency = match unsafe { super::concurrency::resolve_options(playback.concurrency) } {
        Ok(options) => options,
        Err(error) => return status_from_audio_error(error),
    };
    // SAFETY: the caller passes the matrix gains as this function's
    // contract states.
    let mix_matrix =
        match unsafe { acacia_audio_core::ffi::channels::resolve_matrix(playback.mix_matrix) } {
            Ok(matrix) => matrix,
            Err(error) => return status_from_audio_error(error),
        };
    // SAFETY: the caller passes `curve_ptr` as `curve_len` readable points,
    // or a zero length.
    let curve = match unsafe { super::attenuation::curve(playback.curve_ptr, playback.curve_len) } {
        Ok(curve) => curve,
        Err(status) => return status,
    };
    super::voice::with_audio_state_mut(|audio| {
        let mut options = super::resolve_play_options(
            playback.options,
            spatializer,
            preset,
            markers,
            concurrency,
            mix_matrix,
            playback.ambisonic,
            curve,
            None,
            placement.is_some(),
            &audio.memory(),
        )?;
        options.placement = placement;
        let voice = audio.play_oscillator(oscillator, &options)?;
        out.write(voice.0);
        Ok(())
    })
}

/// Start a live oscillator and return its voice id.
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
pub unsafe extern "C" fn acacia_audio_play_oscillator(
    oscillator: In<'_, FfiAudioOscillatorOptions>,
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
    out: Out<'_, u32>,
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
    // SAFETY: this export's contract is the contract of `play`.
    unsafe { play(oscillator, playback, None, out) }
}

/// Start a spatial oscillator at a world position in dimension 2 or 3.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_oscillator`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play_oscillator_at(
    oscillator: In<'_, FfiAudioOscillatorOptions>,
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
    dimension: u8,
    x: f32,
    y: f32,
    z: f32,
    out: Out<'_, u32>,
) -> StatusCode {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        let placement = match dimension {
            #[cfg(feature = "dimension-2d")]
            2 => Some(Placement::At2D(glam::Vec2::new(x, y))),
            #[cfg(feature = "dimension-3d")]
            3 => Some(Placement::At3D(glam::Vec3::new(x, y, z))),
            _ => return value::invalid("oscillator spatial dimension is unavailable"),
        };
        let _ = (x, y, z);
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
        // SAFETY: this export's contract is the contract of `play`.
        unsafe { play(oscillator, playback, placement, out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            oscillator,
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
            dimension,
            x,
            y,
            z,
            out,
        );
        value::invalid("spatial audio is unavailable")
    }
}

/// Start an oscillator attached to an entity with a transform.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_oscillator`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play_oscillator_attached(
    oscillator: In<'_, FfiAudioOscillatorOptions>,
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
    entity: acacia_scripting_core::FfiEntity,
    dimension: u8,
    out: Out<'_, u32>,
) -> StatusCode {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        let placement = match super::placement::attached(entity, dimension) {
            Ok(placement) => placement,
            Err(error) => return error,
        };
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
        // SAFETY: this export's contract is the contract of `play`.
        unsafe { play(oscillator, playback, Some(placement), out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            oscillator,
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
            entity,
            dimension,
            out,
        );
        value::invalid("spatial audio is unavailable")
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_oscillator(
    voice: u32,
    options: In<'_, FfiAudioOscillatorOptions>,
) -> StatusCode {
    match resolve(options) {
        Ok(options) => super::voice::with_audio_state_mut(|audio| {
            audio.set_oscillator(VoiceId(voice), options)
        }),
        Err(error) => error,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_reset_oscillator_phase(voice: u32, phase: f64) -> StatusCode {
    super::voice::with_audio_state_mut(|audio| audio.reset_oscillator_phase(VoiceId(voice), phase))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_oscillator(
    voice: u32,
    out: Out<'_, FfiAudioOscillatorOptions>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let result = read_resource_optional::<AudioState, _>(|audio| audio.oscillator(VoiceId(voice)))
        .flatten()
        .ok_or_else(|| {
            set_last_error("AudioState resource or world not found");
            StatusCode::InternalError
        })
        .and_then(|result| result.map_err(status_from_audio_error))
        .map(|options| FfiAudioOscillatorOptions {
            frequency: options.frequency,
            noise_seed: options.noise_seed,
            waveform: options.waveform as u8,
        });
    value::write(out, result)
}
