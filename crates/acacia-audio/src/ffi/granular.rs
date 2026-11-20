use acacia_scripting_core::abi::{self, ArgError, In, Out};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions,
    FfiAudioGranularOptions, FfiAudioGranularStatus, FfiAudioMixMatrix, FfiAudioPreset, StatusCode,
};

use super::{FfiAudioPlayOptions, status_from_audio_error, value};
use crate::{AudioState, GrainEnvelope, GranularOptions, Placement, VoiceId};

/// The grain configuration a script passed as `arg`, refused when null or
/// out of range.
fn resolve(
    arg: &'static str,
    options: In<'_, FfiAudioGranularOptions>,
) -> Result<GranularOptions, StatusCode> {
    let options = abi::required(options).map_err(|err| report(arg, err))?;
    let envelope = match options.envelope {
        0 => GrainEnvelope::Hann,
        1 => GrainEnvelope::Triangle,
        2 => GrainEnvelope::Sine,
        3 => GrainEnvelope::Trapezoid,
        _ => return Err(value::invalid("unknown grain envelope")),
    };
    if options.looping > 1 {
        return Err(value::invalid("granular looping must be 0 or 1"));
    }
    let resolved = GranularOptions {
        grains_per_second: options.grains_per_second,
        grain_seconds: options.grain_seconds,
        duration_spread: options.duration_spread,
        position_spread_seconds: options.position_spread_seconds,
        grain_pitch: options.grain_pitch,
        pitch_spread_semitones: options.pitch_spread_semitones,
        pan: options.pan,
        pan_spread: options.pan_spread,
        volume: options.volume,
        volume_spread: options.volume_spread,
        probability: options.probability,
        playback_rate: options.playback_rate,
        seed: options.seed,
        max_grains: options.max_grains,
        envelope,
        looping: options.looping != 0,
    };
    resolved.validate().map_err(status_from_audio_error)?;
    Ok(resolved)
}

impl From<GranularOptions> for FfiAudioGranularOptions {
    fn from(options: GranularOptions) -> Self {
        Self {
            grains_per_second: options.grains_per_second,
            grain_seconds: options.grain_seconds,
            duration_spread: options.duration_spread,
            position_spread_seconds: options.position_spread_seconds,
            grain_pitch: options.grain_pitch,
            pitch_spread_semitones: options.pitch_spread_semitones,
            pan: options.pan,
            pan_spread: options.pan_spread,
            volume: options.volume,
            volume_spread: options.volume_spread,
            probability: options.probability,
            playback_rate: options.playback_rate,
            seed: options.seed,
            max_grains: options.max_grains,
            envelope: options.envelope as u8,
            looping: u8::from(options.looping),
        }
    }
}

/// The voice settings every granular play export passes beside its grain
/// configuration: play options, spatializer name bytes, an optional preset
/// and marker positions.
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
    handle: u64,
    granular: In<'_, FfiAudioGranularOptions>,
    playback: Playback<'_>,
    placement: Option<Placement>,
    out: Out<'_, u32>,
) -> StatusCode {
    let granular = match resolve("granular", granular) {
        Ok(options) => options,
        Err(status) => return status,
    };
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let clip = match super::clip::resolve_audio_clip_handle(handle) {
        Ok(clip) => clip,
        Err(error) => return error,
    };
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
    let concurrency =
        match unsafe { super::event::concurrency::resolve_options(playback.concurrency) } {
            Ok(options) => options,
            Err(error) => return status_from_audio_error(error),
        };
    // SAFETY: the caller passes the matrix gains as this function's
    // contract states.
    let mix_matrix = match unsafe { super::channels::resolve_matrix(playback.mix_matrix) } {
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
        let voice = audio.play_granular(&clip, granular, &options)?;
        out.write(voice.0);
        Ok(())
    })
}

/// Start a granular voice over a buffered clip and return its voice id.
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_play_granular(
    handle: u64,
    granular: In<'_, FfiAudioGranularOptions>,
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
    unsafe { play(handle, granular, playback, None, out) }
}

/// Start a spatial granular voice at a world position in dimension 2 or 3.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_granular`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_play_granular_at(
    handle: u64,
    granular: In<'_, FfiAudioGranularOptions>,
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
            _ => return value::invalid("granular spatial dimension is unavailable"),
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
        unsafe { play(handle, granular, playback, placement, out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            handle,
            granular,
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

/// Start a granular voice attached to an entity with a transform.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_granular`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_play_granular_attached(
    handle: u64,
    granular: In<'_, FfiAudioGranularOptions>,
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
        unsafe { play(handle, granular, playback, Some(placement), out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            handle,
            granular,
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

/// Replace a granular voice's configuration; future grains use it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_granular(
    voice: u32,
    options: In<'_, FfiAudioGranularOptions>,
) -> StatusCode {
    match resolve("options", options) {
        Ok(options) => {
            super::voice::with_audio_state_mut(|audio| audio.set_granular(VoiceId(voice), options))
        }
        Err(error) => error,
    }
}

fn read<T>(f: impl FnOnce(&AudioState) -> Result<T, crate::AudioError>) -> Result<T, StatusCode> {
    read_resource_optional::<AudioState, _>(f)
        .flatten()
        .ok_or_else(|| {
            set_last_error("AudioState resource or world not found");
            StatusCode::InternalError
        })?
        .map_err(status_from_audio_error)
}

/// Writes the last accepted grain configuration to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_granular(
    voice: u32,
    out: Out<'_, FfiAudioGranularOptions>,
) -> StatusCode {
    value::write(
        out,
        read(|audio| audio.granular(VoiceId(voice))).map(Into::into),
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_seek_granular(
    voice: u32,
    seconds: f64,
    interpolation_seconds: f32,
) -> StatusCode {
    super::voice::with_audio_state_mut(|audio| {
        audio.seek_granular(VoiceId(voice), seconds, interpolation_seconds)
    })
}

/// Writes the source playhead and grain pool state from the last render
/// block to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_granular_status(
    voice: u32,
    out: Out<'_, FfiAudioGranularStatus>,
) -> StatusCode {
    let result = read(|audio| audio.granular_monitor(VoiceId(voice))).map(|monitor| {
        let status = monitor.read();
        FfiAudioGranularStatus {
            playhead_seconds: status.playhead_seconds,
            dropped_grains: status.dropped_grains,
            active_grains: status.active_grains,
            reserved: 0,
        }
    });
    value::write(out, result)
}
