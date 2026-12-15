use super::*;
use crate::ffi_types::{
    FfiMidiFileEventInfo, FfiMidiFileInfo, FfiMidiFileTimedInfo, FfiMidiFileTimelineInfo, FfiMidiFileTrackInfo,
};
use acacia_audio_midi::{
    file::MidiFile, file::MidiFileEvent, file::MidiFileEventKind, file::MidiFileOptions, file::MidiFileTimeline,
};
use types::{event_info, file_info, timed_info, timeline_info};

pub mod playback;

pub mod types;
pub use playback::{
    acacia_audio_midi_file_playback_create, acacia_audio_midi_file_playback_loop,
    acacia_audio_midi_file_playback_pause, acacia_audio_midi_file_playback_peek, acacia_audio_midi_file_playback_read,
    acacia_audio_midi_file_playback_seek, acacia_audio_midi_file_playback_status, acacia_audio_midi_file_playback_stop,
    acacia_audio_midi_file_playback_timeline,
};

fn file<T>(id: u64, f: impl FnOnce(&MidiFile) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    change(id, |entry| {
        let Entry::File(file) = entry else {
            return Err(value::invalid("MIDI handle is not a file"));
        };
        f(file)
    })
}

pub(super) fn timeline<T>(
    id: u64,
    f: impl FnOnce(&MidiFileTimeline) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    change(id, |entry| {
        let Entry::Timeline(timeline) = entry else {
            return Err(value::invalid("MIDI handle is not a file timeline"));
        };
        f(timeline)
    })
}

fn payload(event: &MidiFileEvent) -> &[u8] {
    match &event.kind {
        MidiFileEventKind::Channel(message) => message.as_bytes(),
        MidiFileEventKind::SystemExclusive { data, .. } | MidiFileEventKind::Meta { data, .. } => data,
    }
}

/// Opens `out` as a payload destination: null with zero capacity, or
/// `capacity` writable bytes.
///
/// # Safety
/// A non-null `out` must hold `capacity` writable bytes, disjoint from any
/// other argument.
unsafe fn destination<'a>(out: *mut u8, capacity: i32) -> Result<&'a mut [std::mem::MaybeUninit<u8>], StatusCode> {
    // SAFETY: the caller passes `out` as null with zero capacity or writable
    // for `capacity` bytes, as this function's contract states.
    unsafe { abi::out_slice(out, capacity) }.map_err(|err| report("out", err))
}

/// Copies the event's whole payload into `out` when it fits, and returns the
/// payload's byte count.
fn copy_payload(event: &MidiFileEvent, out: &mut [std::mem::MaybeUninit<u8>]) -> i32 {
    abi::copy_exact(out, payload(event)).required as i32
}

/// Parses `data` as a standard MIDI file and writes its handle to `out`.
///
/// # Safety
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_file_parse(
    memory: u64,
    data: *const u8,
    length: i32,
    max_bytes: u32,
    max_events: u32,
    max_tracks: u16,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        // SAFETY: the caller passes `data` as readable for `length` bytes, as
        // this export's contract states.
        let data = unsafe { abi::slice(data, length) };
        let result = data
            .map_err(|err| report("data", err))
            .and_then(|data| {
                MidiFile::parse(
                    &crate::device::memory::resolve(memory)?,
                    data,
                    MidiFileOptions {
                        max_bytes,
                        max_events,
                        max_tracks,
                    },
                )
                .map_err(status_from_audio_error)
            })
            .and_then(|file| insert(Entry::File(file)));
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_info(id: u64, out: Out<'_, FfiMidiFileInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| value::write(out, file(id, |file| Ok(file_info(file)))))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_track_info(
    id: u64,
    track: u16,
    out: Out<'_, FfiMidiFileTrackInfo>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = file(id, |file| {
            let track = file
                .tracks()
                .get(usize::from(track))
                .ok_or_else(|| value::invalid("MIDI track is out of range"))?;
            Ok(FfiMidiFileTrackInfo {
                duration_ticks: track.duration_ticks(),
                event_count: track.events().len() as u32,
            })
        });
        value::write(out, result)
    })
}

/// Return required payload bytes or -1 on error. Info is written even for a
/// short destination; payload is copied only when the whole event fits.
///
/// # Safety
/// `out` must hold `capacity` writable bytes, or be null for zero capacity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_file_event(
    id: u64,
    track: u16,
    index: u32,
    out: *mut u8,
    capacity: i32,
    info: Out<'_, FfiMidiFileEventInfo>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null with zero capacity or writable
        // for `capacity` bytes, as this export's contract states.
        let Ok(out) = (unsafe { destination(out, capacity) }) else {
            return -1;
        };
        if info.is_null() {
            report("info", ArgError::Null { len: None });
            return -1;
        }
        file(id, |file| {
            let event = file
                .tracks()
                .get(usize::from(track))
                .and_then(|track| track.events().get(index as usize))
                .ok_or_else(|| value::invalid("MIDI track or event is out of range"))?;
            info.write(event_info(event));
            Ok(copy_payload(event, out))
        })
        .unwrap_or(-1)
    })
}

/// Builds a sample timeline of `sequence` and writes its handle to `out`. The
/// timeline owns its file data.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_timeline_create(
    id: u64,
    sequence: u16,
    sample_rate: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = file(id, |file| Ok(file.clone()))
            .and_then(|file| file.timeline(sequence, sample_rate).map_err(status_from_audio_error))
            .and_then(|timeline| insert(Entry::Timeline(timeline)));
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_timeline_info(id: u64, out: Out<'_, FfiMidiFileTimelineInfo>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| value::write(out, timeline(id, |timeline| Ok(timeline_info(timeline)))))
}

/// Return required payload bytes or -1. A short destination receives only info.
///
/// # Safety
/// `out` must hold `capacity` writable bytes, or be null for zero capacity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_file_timeline_event(
    id: u64,
    index: u32,
    out: *mut u8,
    capacity: i32,
    info: Out<'_, FfiMidiFileTimedInfo>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null with zero capacity or writable
        // for `capacity` bytes, as this export's contract states.
        let Ok(out) = (unsafe { destination(out, capacity) }) else {
            return -1;
        };
        if info.is_null() {
            report("info", ArgError::Null { len: None });
            return -1;
        }
        timeline(id, |timeline| {
            let event = timeline
                .event(index as usize)
                .ok_or_else(|| value::invalid("MIDI timeline event is out of range"))?;
            info.write(timed_info(event));
            Ok(copy_payload(event.event, out))
        })
        .unwrap_or(-1)
    })
}
