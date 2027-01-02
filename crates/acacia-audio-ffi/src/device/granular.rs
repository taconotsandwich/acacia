use crate::conversions::IntoFfi;
use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions, FfiAudioGranularOptions,
    FfiAudioGranularStatus, FfiAudioMixMatrix,
};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::engine::Validate;
use acacia_ffi_abi::{self as abi, ArgError, In, Out};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};

use super::options::FfiAudioPlayOptions;
use super::playback_common::Playback;
use super::status_from_audio_error;
use crate::value;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_voice::{voice::granular::AudioGrainEnvelope, voice::granular::AudioGranularOptions};
/// The grain configuration a script passed as `arg`, refused when null or
/// out of range.
pub(crate) fn resolve(
    arg: &'static str,
    options: In<'_, FfiAudioGranularOptions>,
) -> Result<AudioGranularOptions, StatusCode> {
    let options = abi::required(options).map_err(|err| report(arg, err))?;
    let envelope = match options.envelope {
        0 => AudioGrainEnvelope::Hann,
        1 => AudioGrainEnvelope::Triangle,
        2 => AudioGrainEnvelope::Sine,
        3 => AudioGrainEnvelope::Trapezoid,
        _ => return Err(value::invalid("unknown grain envelope")),
    };
    if options.looping > 1 {
        return Err(value::invalid("granular looping must be 0 or 1"));
    }
    let resolved = AudioGranularOptions::default()
        .with_grains_per_second(options.grains_per_second)
        .with_grain_seconds(options.grain_seconds)
        .with_duration_spread(options.duration_spread)
        .with_position_spread_seconds(options.position_spread_seconds)
        .with_grain_pitch(options.grain_pitch)
        .with_pitch_spread_semitones(options.pitch_spread_semitones)
        .with_pan(options.pan)
        .with_pan_spread(options.pan_spread)
        .with_volume(options.volume)
        .with_volume_spread(options.volume_spread)
        .with_probability(options.probability)
        .with_playback_rate(options.playback_rate)
        .with_seed(options.seed)
        .with_max_grains(options.max_grains)
        .with_envelope(envelope)
        .with_looping(options.looping != 0);
    resolved.validate().map_err(status_from_audio_error)?;
    Ok(resolved)
}

/// Start a granular voice over a buffered clip with optional spatial placement and return its voice id.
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
    acacia_ffi_abi::guard(|| {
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
        let prepared = match unsafe { playback.prepare() } {
            Ok(prepared) => prepared,
            Err(status) => return status,
        };
        let placement = match prepared.resolve_placement() {
            Ok(placement) => placement,
            Err(status) => return status,
        };
        let mut prepared = Some(prepared);
        super::voice::with_audio_state_mut(|audio| {
            let options = prepared
                .take()
                .expect("playback prepared once")
                .into_options(placement, &audio.memory())?;
            let voice = audio.play_granular(&clip, granular, &options)?;
            out.write(voice.raw());
            Ok(())
        })
    })
}

/// Replace a granular voice's configuration; future grains use it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_granular(voice: u32, options: In<'_, FfiAudioGranularOptions>) -> StatusCode {
    acacia_ffi_abi::guard(|| match resolve("options", options) {
        Ok(options) => {
            super::voice::with_audio_state_mut(|audio| audio.set_granular(AudioVoiceId::from_raw(voice), options))
        }
        Err(error) => error,
    })
}

fn read<T>(f: impl FnOnce(&AudioState) -> Result<T, acacia_audio_core::AudioError>) -> Result<T, StatusCode> {
    crate::read_audio_optional(f)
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
pub extern "C" fn acacia_audio_voice_get_granular(voice: u32, out: Out<'_, FfiAudioGranularOptions>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        value::write(
            out,
            read(|audio| audio.granular(AudioVoiceId::from_raw(voice))).map(IntoFfi::into_ffi),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_seek_granular(voice: u32, seconds: f64, interpolation_seconds: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        super::voice::with_audio_state_mut(|audio| {
            audio.seek_granular(AudioVoiceId::from_raw(voice), seconds, interpolation_seconds)
        })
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
    acacia_ffi_abi::guard(|| {
        let result = read(|audio| audio.granular_monitor(AudioVoiceId::from_raw(voice))).map(|monitor| {
            let status = monitor.read();
            FfiAudioGranularStatus {
                playhead_seconds: status.playhead_seconds,
                dropped_grains: status.dropped_grains,
                active_grains: status.active_grains,
                reserved: 0,
            }
        });
        value::write(out, result)
    })
}
