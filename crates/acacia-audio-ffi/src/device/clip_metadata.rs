use crate::conversions::IntoFfi;
use crate::ffi_types::{FfiAudioCue, FfiAudioSampleLoop, FfiAudioSpeakerLayout};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, IdOut, In, Out};
use acacia_scripting_core::error_buffer::report;

use super::{clip::resolve_audio_clip_handle, status_from_audio_error};
use crate::value;

/// Read the clip's first-order soundfield format: 0 Ambix, 1 FuMa. `present`
/// is zero for ordinary PCM. Failures leave both outputs unchanged.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_ambisonic_format(
    handle: u64,
    format: Out<'_, u8>,
    present: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if format.is_null() {
            return report("format", ArgError::Null { len: None });
        }
        if present.is_null() {
            return report("present", ArgError::Null { len: None });
        }
        match resolve_audio_clip_handle(handle) {
            Ok(clip) => {
                let value = clip.ambisonic_format();
                format.write(value.map_or(0, |format| format as u8));
                present.write(u8::from(value.is_some()));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Publishes a copy of the clip carrying soundfield metadata and sharing its
/// PCM: format -1 clears the tag, 0 is Ambix and 1 FuMa. The returned asset
/// handle owns the copy until released with `acacia_asset_handle_release`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_with_ambisonic_format(
    handle: u64,
    format: i32,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let format = match format {
            -1 => None,
            0 => Some(acacia_audio_core::AmbisonicFormat::Ambix),
            1 => Some(acacia_audio_core::AmbisonicFormat::Fuma),
            _ => {
                return value::invalid("ambisonic format must be -1 (ordinary), 0 (Ambix), or 1 (FuMa)");
            }
        };
        let result = resolve_audio_clip_handle(handle).and_then(|clip| {
            clip.as_ref()
                .clone()
                .with_ambisonic_format(format)
                .map_err(status_from_audio_error)
        });
        match result {
            Ok(clip) => super::clip::publish_audio_clip(clip, out_id, out_handle),
            Err(status) => status,
        }
    })
}

/// Read the clip's speaker layout, the default for its channel count when the
/// source declared none. Failures leave `out` unchanged.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_speaker_layout(handle: u64, out: Out<'_, FfiAudioSpeakerLayout>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = resolve_audio_clip_handle(handle).and_then(|clip| {
            clip.speaker_layout()
                .map(|layout| IntoFfi::into_ffi(&layout))
                .map_err(status_from_audio_error)
        });
        value::write(out, result)
    })
}

/// Publishes a copy of the clip carrying `layout` and sharing its PCM. The
/// returned asset handle owns the copy until released with `acacia_asset_handle_release`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_with_speaker_layout(
    handle: u64,
    layout: In<'_, FfiAudioSpeakerLayout>,
    out_id: IdOut<'_>,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_id.is_null() {
            return report("out_id", ArgError::Null { len: None });
        }
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }
        let layout = match crate::conversions::channels::layout("layout", layout) {
            Ok(layout) => layout,
            Err(status) => return status,
        };
        let result = resolve_audio_clip_handle(handle).and_then(|clip| {
            clip.as_ref()
                .clone()
                .with_speaker_layout(layout)
                .map_err(status_from_audio_error)
        });
        match result {
            Ok(clip) => super::clip::publish_audio_clip(clip, out_id, out_handle),
            Err(status) => status,
        }
    })
}

/// Number of cues, or -1 on invalid handle or an unrepresentable count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_cue_count(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| count(handle, false))
}

/// Number of sampler loops, or -1 on invalid handle or an unrepresentable count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_loop_count(handle: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| count(handle, true))
}

fn count(handle: u64, loops: bool) -> i32 {
    let Ok(clip) = resolve_audio_clip_handle(handle) else {
        return -1;
    };
    let count = if loops {
        clip.metadata.loops.len()
    } else {
        clip.metadata.cues.len()
    };
    i32::try_from(count).unwrap_or_else(|_| {
        value::invalid("audio clip metadata count exceeds ABI limits");
        -1
    })
}

/// Read one cue. Failures leave `out` unchanged.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_cue(handle: u64, index: u32, out: Out<'_, FfiAudioCue>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = resolve_audio_clip_handle(handle).and_then(|clip| {
            let cue = clip
                .metadata
                .cues
                .get(index as usize)
                .ok_or_else(|| value::invalid("audio cue index is out of range"))?;
            Ok(FfiAudioCue {
                frame: cue.frame,
                id: cue.id,
                reserved: 0,
            })
        });
        value::write(out, result)
    })
}

/// Returns UTF-8 byte length, or -1 on error. Kind 0 is the label, 1 the note.
/// A null or short buffer queries length without copying; no terminator is added.
///
/// # Safety
///
/// `out` must be null or point to at least `capacity` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_clip_get_cue_text(
    handle: u64,
    index: u32,
    kind: u8,
    out: *mut u8,
    capacity: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let Ok(clip) = resolve_audio_clip_handle(handle) else {
            return -1;
        };
        let Some(cue) = clip.metadata.cues.get(index as usize) else {
            value::invalid("audio cue index is out of range");
            return -1;
        };
        let text = match kind {
            0 => &cue.label,
            1 => &cue.note,
            _ => {
                value::invalid("audio cue text kind is invalid");
                return -1;
            }
        };
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = unsafe { abi::query_out_slice(out, capacity) };
        value::copy_text(text, out)
    })
}

/// Read one sampler loop. Failures leave `out` unchanged.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_loop(handle: u64, index: u32, out: Out<'_, FfiAudioSampleLoop>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = resolve_audio_clip_handle(handle).and_then(|clip| {
            let sample_loop = clip
                .metadata
                .loops
                .get(index as usize)
                .ok_or_else(|| value::invalid("audio sample loop index is out of range"))?;
            Ok(FfiAudioSampleLoop {
                start: sample_loop.start,
                end: sample_loop.end,
                id: sample_loop.id,
                kind: sample_loop.kind,
                fraction: sample_loop.fraction,
                play_count: sample_loop.play_count,
            })
        });
        value::write(out, result)
    })
}
