use acacia_scripting_core::abi::{self, Out};
use acacia_scripting_core::{FfiAudioCue, FfiAudioSampleLoop, StatusCode};

use super::{clip::resolve_audio_clip_handle, value};

/// Number of cues, or -1 on invalid handle or an unrepresentable count.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_cue_count(handle: u64) -> i32 {
    count(handle, false)
}

/// Number of sampler loops, or -1 on invalid handle or an unrepresentable count.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_loop_count(handle: u64) -> i32 {
    count(handle, true)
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_cue(
    handle: u64,
    index: u32,
    out: Out<'_, FfiAudioCue>,
) -> StatusCode {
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
}

/// Returns UTF-8 byte length, or -1 on error. Kind 0 is the label, 1 the note.
/// A null or short buffer queries length without copying; no terminator is added.
///
/// # Safety
///
/// `out` must be null or point to at least `capacity` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_clip_get_cue_text(
    handle: u64,
    index: u32,
    kind: u8,
    out: *mut u8,
    capacity: i32,
) -> i32 {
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
}

/// Read one sampler loop. Failures leave `out` unchanged.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_clip_get_loop(
    handle: u64,
    index: u32,
    out: Out<'_, FfiAudioSampleLoop>,
) -> StatusCode {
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
}
