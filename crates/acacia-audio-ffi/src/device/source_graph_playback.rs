use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock};

use crate::device::types::FfiAudioPreset;
use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::handle_ids::alloc_handle;
use acacia_scripting_core::{
    FfiAudioAmbisonicOptions, FfiAudioAttenuationPoint, FfiAudioConcurrencyOptions,
    FfiAudioGraphClip, FfiAudioMixMatrix, StatusCode,
};

use super::{FfiAudioPlayOptions, status_from_audio_error};
use acacia_audio_core::VoiceId;
use acacia_audio_core::ffi::value;
use acacia_audio_mixer::state::options::Placement;
use acacia_audio_source_graph::{GraphValue, SourceGraph, SourceGraphOptions};

const MAX_INPUT_NAME: u32 = 128;

static PROGRAMS: OnceLock<Mutex<BTreeMap<u64, SourceGraph>>> = OnceLock::new();
fn programs() -> Result<MutexGuard<'static, BTreeMap<u64, SourceGraph>>, StatusCode> {
    PROGRAMS
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| value::invalid("graph registry is unavailable"))
}

/// Prepares an immutable program. Each play owns independent render state.
///
/// # Safety
///
/// `data` must be readable for `length` bytes and `clips` for `clip_count`
/// bindings, each binding's key for its `key_length` bytes.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_source_graph_prepare(
    memory: u64,
    data: *const u8,
    length: u32,
    sample_rate: u32,
    tail_seconds: f32,
    control_capacity: u32,
    clips: *const FfiAudioGraphClip,
    clip_count: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    // SAFETY: the caller passes `data` readable for `length` bytes, as this
    // export's contract states.
    let data = unsafe { abi::slice(data, length) };
    // SAFETY: the caller passes `clips` readable for `clip_count` bindings,
    // as this export's contract states.
    let clips = unsafe { abi::slice(clips, clip_count) };
    let result = (|| {
        let memory = super::memory::resolve(memory)?;
        let definition = super::source_graph::decode(data.map_err(|err| report("data", err))?)?;
        let bindings = clips.map_err(|err| report("clips", err))?;
        // SAFETY: the caller passes each binding's key readable for its
        // `key_length` bytes, as this export's contract states.
        let clips = unsafe { super::source_graph::clip_bindings(bindings, &memory) }?;
        let banks = super::source_graph::banks();
        let processors = super::source_graph::processors();
        let graph = definition
            .prepare(
                &memory,
                processors
                    .as_ref()
                    .map(|processors| processors as &dyn acacia_audio_source_graph::DspLookup),
                sample_rate,
                SourceGraphOptions {
                    tail_seconds,
                    control_capacity,
                },
                |key| super::source_graph::resolve(&clips, banks.as_ref(), key),
            )
            .map_err(super::status_from_audio_error)?;
        let handle = alloc_handle();
        programs()?.insert(handle, graph);
        Ok(handle)
    })();
    value::write(out, result)
}

/// Releases a prepared program. Playing voices retain their own processors and assets.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_source_graph_release(handle: u64) -> StatusCode {
    match programs().map(|mut programs| programs.remove(&handle)) {
        Ok(Some(_)) => StatusCode::Ok,
        Ok(None) => value::invalid("graph program handle is invalid"),
        Err(error) => error,
    }
}

/// Installs a fresh graph on the same voice at a DSP sample. The replacement
/// temporarily requires resources for both programs; failure keeps the old one.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_graph_replace(
    voice: u32,
    handle: u64,
    at: u64,
    fade_seconds: f32,
    fade_shape: u8,
) -> StatusCode {
    let graph = match programs().and_then(|programs| {
        programs
            .get(&handle)
            .cloned()
            .ok_or_else(|| value::invalid("graph program handle is invalid"))
    }) {
        Ok(graph) => graph,
        Err(error) => return error,
    };
    let fade = match acacia_audio_mixer::ffi::options::resolve_fade(fade_seconds, fade_shape) {
        Ok(fade) => fade,
        Err(error) => return status_from_audio_error(error),
    };
    super::voice::with_audio_state_mut(|audio| {
        audio.replace_graph(VoiceId(voice), &graph, at, fade)
    })
}

/// Reports Idle=0, Pending=1, Active=2, Complete=3, Rejected=4.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_graph_replacement_state(
    voice: u32,
    out: Out<'_, u32>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    super::voice::with_audio_state_mut(|audio| {
        let state = audio.graph_replacement_state(VoiceId(voice))?;
        out.write(state as u32);
        Ok(())
    })
}

/// The voice settings every graph play export passes beside its program:
/// play options, spatializer name bytes, an optional preset and marker
/// positions.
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
    playback: Playback<'_>,
    placement: Option<Placement>,
    out: Out<'_, u32>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let graph = match programs().and_then(|programs| {
        programs
            .get(&handle)
            .cloned()
            .ok_or_else(|| value::invalid("graph program handle is invalid"))
    }) {
        Ok(graph) => graph,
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
        let voice = audio.play(&graph, &options)?;
        out.write(voice.0);
        Ok(())
    })
}

/// Start a prepared graph program and return its voice id.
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
pub unsafe extern "C" fn acacia_audio_play_source_graph(
    handle: u64,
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
    unsafe { play(handle, playback, None, out) }
}

/// Start a spatial graph program at a world position in dimension 2 or 3.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_source_graph`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play_source_graph_at(
    handle: u64,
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
            2 => Placement::At2D(glam::Vec2::new(x, y)),
            #[cfg(feature = "dimension-3d")]
            3 => Placement::At3D(glam::Vec3::new(x, y, z)),
            _ => return value::invalid("graph spatial dimension is unavailable"),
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
        unsafe { play(handle, playback, Some(placement), out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            handle,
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

/// Start a graph program attached to an entity with a transform.
///
/// # Safety
///
/// The contract of [`acacia_audio_play_source_graph`].
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
pub unsafe extern "C" fn acacia_audio_play_source_graph_attached(
    handle: u64,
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
        unsafe { play(handle, playback, Some(placement), out) }
    }
    #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
    {
        let _ = (
            handle,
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

/// # Safety
///
/// `name` must be readable for `length` bytes.
unsafe fn control(
    voice: u32,
    name: *const u8,
    length: u32,
    value: Option<GraphValue>,
    at: u64,
) -> StatusCode {
    if length == 0 || length > MAX_INPUT_NAME {
        return value::invalid("graph input name length is outside 1..=128");
    }
    // SAFETY: the caller passes `name` readable for `length` bytes.
    let name = match value::name("name", unsafe { abi::utf8(name, length) }) {
        Ok(name) => name,
        Err(error) => return error,
    };
    super::voice::with_audio_state_mut(|audio| match value {
        Some(value) => audio.set_graph_value(VoiceId(voice), name, value, at),
        None => audio.trigger_graph(VoiceId(voice), name, at),
    })
}

/// # Safety
///
/// `name` must be readable for `length` bytes of UTF-8.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_graph_set_float(
    voice: u32,
    name: *const u8,
    length: u32,
    value: f32,
    at: u64,
) -> StatusCode {
    // SAFETY: this export's contract is the contract of `control`.
    unsafe { control(voice, name, length, Some(GraphValue::Float(value)), at) }
}

/// # Safety
///
/// `name` must be readable for `length` bytes of UTF-8.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_graph_set_integer(
    voice: u32,
    name: *const u8,
    length: u32,
    value: i32,
    at: u64,
) -> StatusCode {
    // SAFETY: this export's contract is the contract of `control`.
    unsafe { control(voice, name, length, Some(GraphValue::Integer(value)), at) }
}

/// # Safety
///
/// `name` must be readable for `length` bytes of UTF-8. `value` must be 0 or 1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_graph_set_boolean(
    voice: u32,
    name: *const u8,
    length: u32,
    value: u8,
    at: u64,
) -> StatusCode {
    if value > 1 {
        return value::invalid("graph boolean must be 0 or 1");
    }
    // SAFETY: this export's contract is the contract of `control`.
    unsafe {
        control(
            voice,
            name,
            length,
            Some(GraphValue::Boolean(value != 0)),
            at,
        )
    }
}

/// # Safety
///
/// `name` must be readable for `length` bytes of UTF-8.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_graph_trigger(
    voice: u32,
    name: *const u8,
    length: u32,
    at: u64,
) -> StatusCode {
    // SAFETY: this export's contract is the contract of `control`.
    unsafe { control(voice, name, length, None, at) }
}
