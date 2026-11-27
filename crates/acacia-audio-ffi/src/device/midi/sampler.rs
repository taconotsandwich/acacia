use super::*;
use crate::device::FfiAudioPlayOptions;
use crate::device::voice::with_audio_state_mut;
use crate::ffi_types::FfiAudioPreset;
use crate::ffi_types::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions,
    FfiAudioMixMatrix, FfiMidiSamplerOptions, FfiMidiSamplerStatus,
};
use acacia_audio_core::VoiceId;
use acacia_audio_device::AudioState;
use acacia_audio_mixer::state::options::Placement;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::abi::In;
use acacia_scripting_core::ffi::access::read_resource;
use types::{resolve_sampler_options, sampler_options_info, sampler_status_info};

pub mod types;

/// The voice settings every MIDI play export passes beside its sampler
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

/// The play options `playback` describes for a voice at `placement`, with
/// the storage they reserve in `memory`.
///
/// # Safety
///
/// The contract of [`play`].
unsafe fn play_options(
    playback: Playback<'_>,
    placement: Option<Placement>,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<crate::device::options::ResolvedPlayOptions, StatusCode> {
    // SAFETY: the caller passes `spatializer_ptr` as `spatializer_len`
    // readable bytes, or a zero length.
    let spatializer = unsafe { abi::slice(playback.spatializer_ptr, playback.spatializer_len) }
        .map_err(|err| report("spatializer_ptr", err))?;
    // SAFETY: the caller passes the preset's arrays as this function's
    // contract states.
    let preset = unsafe { crate::device::preset::optional(playback.preset) }?;
    // SAFETY: the caller passes `markers_ptr` as `markers_len` readable
    // floats, or a zero length.
    let markers =
        unsafe { crate::device::marker_positions(playback.markers_ptr, playback.markers_len) }?;
    // SAFETY: the caller passes the concurrency groups as this function's
    // contract states.
    let concurrency = unsafe { crate::device::concurrency::resolve_options(playback.concurrency) }
        .map_err(status_from_audio_error)?;
    // SAFETY: the caller passes the matrix gains as this function's contract
    // states.
    let mix_matrix = unsafe { crate::conversions::channels::resolve_matrix(playback.mix_matrix) }
        .map_err(status_from_audio_error)?;
    // SAFETY: the caller passes `curve_ptr` as `curve_len` readable points,
    // or a zero length.
    let curve =
        unsafe { crate::device::attenuation::curve(playback.curve_ptr, playback.curve_len) }?;
    let mut options = crate::device::resolve_play_options(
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
        memory,
    )
    .map_err(status_from_audio_error)?;
    options.placement = placement;
    Ok(options)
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
    bank: u64,
    timeline: u64,
    sampler: In<'_, FfiMidiSamplerOptions>,
    playback: Playback<'_>,
    placement: Option<Placement>,
    out: Out<'_, u32>,
) -> StatusCode {
    let prepared = (|| {
        let sampler = abi::required(sampler).map_err(|err| report("sampler", err))?;
        let sampler = resolve_sampler_options(*sampler)?;
        let out = value::output(out)?;
        let bank = bank::bank(bank)?;
        let timeline = (timeline != 0)
            .then(|| file::timeline(timeline, |value| Ok(value.clone())))
            .transpose()?;
        let memory = read_resource::<AudioState, _>(AudioState::memory)?;
        // SAFETY: the caller passes `playback` as this function's contract
        // states.
        let options = unsafe { play_options(playback, placement, &memory) }?;
        Ok::<_, StatusCode>((sampler, out, bank, timeline, options))
    })();
    let (sampler, out, bank, timeline, options) = match prepared {
        Ok(prepared) => prepared,
        Err(status) => return status,
    };
    with_audio_state_mut(|audio| {
        let voice = audio.play_midi(&bank, timeline.as_ref(), sampler, &options)?;
        out.write(voice.0);
        Ok(())
    })
}

/// Start a sample-bank voice and return its voice id. Timeline zero selects
/// live MIDI input without a file; `bank` must be a live bank handle.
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
pub unsafe extern "C" fn acacia_audio_play_midi(
    bank: u64,
    timeline: u64,
    sampler: In<'_, FfiMidiSamplerOptions>,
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
    unsafe { play(bank, timeline, sampler, playback, None, out) }
}

/// Start a spatial sample-bank voice at a world position in dimension 2 or 3.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_midi`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_play_midi_at(
    bank: u64,
    timeline: u64,
    sampler: In<'_, FfiMidiSamplerOptions>,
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
            _ => return value::invalid("MIDI spatial dimension is unavailable"),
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
        unsafe { play(bank, timeline, sampler, playback, placement, out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            bank,
            timeline,
            sampler,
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

/// Start a sample-bank voice attached to an entity with a transform.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_midi`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_audio_play_midi_attached(
    bank: u64,
    timeline: u64,
    sampler: In<'_, FfiMidiSamplerOptions>,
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
    entity: FfiEntity,
    dimension: u8,
    out: Out<'_, u32>,
) -> StatusCode {
    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    {
        let placement = match crate::device::placement::attached(entity, dimension) {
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
        unsafe { play(bank, timeline, sampler, playback, Some(placement), out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            bank,
            timeline,
            sampler,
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

/// Write a MIDI voice's accepted sampler configuration to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_get_midi_sampler(
    voice: u32,
    out: Out<'_, FfiMidiSamplerOptions>,
) -> StatusCode {
    let result = read_resource::<AudioState, _>(|audio| audio.midi_sampler(VoiceId(voice)))
        .and_then(|value| {
            value
                .map(sampler_options_info)
                .map_err(status_from_audio_error)
        });
    value::write(out, result)
}

/// Write a monitor handle for a MIDI voice to `out`. Release it with
/// `acacia_audio_midi_release`; it remains readable after the voice ends.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_midi_monitor_create(
    voice: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let result = read_resource::<AudioState, _>(|audio| audio.midi_sampler_monitor(VoiceId(voice)))
        .and_then(|value| value.map_err(status_from_audio_error))
        .and_then(|value| insert(Entry::SamplerMonitor(value)));
    value::write(out, result)
}

/// Write the latest status a sampler monitor observed to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_monitor_read(
    id: u64,
    out: Out<'_, FfiMidiSamplerStatus>,
) -> StatusCode {
    let result = change(id, |entry| {
        let Entry::SamplerMonitor(monitor) = entry else {
            return Err(value::invalid("MIDI handle is not a sampler monitor"));
        };
        Ok(sampler_status_info(monitor.read()))
    });
    value::write(out, result)
}

/// Queue one complete MIDI message on a sampler voice at the scheduled time.
///
/// # Safety
///
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_voice_send_midi(
    voice: u32,
    time_kind: u8,
    time: u64,
    data: *const u8,
    length: i32,
) -> StatusCode {
    // SAFETY: the caller passes `data` as `length` readable bytes, or a zero
    // length.
    let bytes = match message_bytes(unsafe { abi::slice(data, length) }) {
        Ok(bytes) => bytes,
        Err(status) => return status,
    };
    let at = match crate::device::schedule::resolve(time_kind, time) {
        Ok(at) => at,
        Err(error) => return status_from_audio_error(error),
    };
    with_audio_state_mut(|audio| audio.send_midi_bytes(VoiceId(voice), bytes, at))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_clear_midi_messages(voice: u32) -> StatusCode {
    with_audio_state_mut(|audio| audio.clear_midi_messages(VoiceId(voice)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_set_midi_looping(voice: u32, looping: u8) -> StatusCode {
    if looping > 1 {
        return value::invalid("MIDI looping must be 0 or 1");
    }
    with_audio_state_mut(|audio| audio.set_midi_looping(VoiceId(voice), looping != 0))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_voice_seek_midi(voice: u32, frame: u64) -> StatusCode {
    with_audio_state_mut(|audio| audio.seek_midi(VoiceId(voice), frame))
}
