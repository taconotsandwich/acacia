use super::types::{dispatch_info, playback_status};
use super::*;
use crate::ffi_types::{FfiMidiFileDispatchInfo, FfiMidiFilePlaybackStatus};
use acacia_audio_device::AudioState;
use acacia_audio_midi_io::{MidiFilePlayback, MidiFilePlaybackInternal as _};
use acacia_scripting_core::ffi::access::read_resource;

fn playback<T>(id: u64, f: impl FnOnce(&mut MidiFilePlayback) -> Result<T, StatusCode>) -> Result<T, StatusCode> {
    change(id, |entry| {
        let Entry::Playback(playback) = entry else {
            return Err(value::invalid("MIDI handle is not file playback"));
        };
        f(playback)
    })
}

/// Starts playing the timeline at `time` and writes the playback handle to
/// `out`. Requires the current world's AudioState.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_create(
    id: u64,
    time_kind: u8,
    time: u64,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = (|| {
            let timeline = timeline(id, |timeline| Ok(timeline.clone()))?;
            let at = crate::device::schedule::resolve(time_kind, time).map_err(status_from_audio_error)?;
            let player = read_resource::<AudioState, _>(|audio| MidiFilePlayback::new(audio, timeline, at))?
                .map_err(status_from_audio_error)?;
            insert(Entry::Playback(player))
        })();
        value::write(out, result)
    })
}

/// Writes a handle to an independent copy of the playback's timeline to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_timeline(id: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result =
            playback(id, |player| Ok(player.timeline().clone())).and_then(|timeline| insert(Entry::Timeline(timeline)));
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_status(
    id: u64,
    out: Out<'_, FfiMidiFilePlaybackStatus>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let result = playback(id, |player| {
            player.status().map(playback_status).map_err(status_from_audio_error)
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_seek(id: u64, frame: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        playback(id, |player| player.seek(frame).map_err(status_from_audio_error))
            .err()
            .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_pause(id: u64, paused: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if paused > 1 {
            return value::invalid("MIDI paused flag must be zero or one");
        }
        playback(id, |player| {
            player.set_paused(paused != 0).map_err(status_from_audio_error)
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_loop(id: u64, looping: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if looping > 1 {
            return value::invalid("MIDI looping flag must be zero or one");
        }
        playback(id, |player| {
            player.set_looping(looping != 0).map_err(status_from_audio_error)
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_stop(id: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        playback(id, |player| {
            player.stop();
            Ok(())
        })
        .err()
        .unwrap_or(StatusCode::Ok)
    })
}

/// Return 1 when an event is due, 0 otherwise, -1 on error. Never consumes it.
/// `info` is untouched when nothing is due.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_file_playback_peek(id: u64, info: Out<'_, FfiMidiFileDispatchInfo>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if info.is_null() {
            report("info", ArgError::Null { len: None });
            return -1;
        }
        playback(id, |player| {
            let mut found = 0;
            player
                .pop_due_if(|event| {
                    info.write(dispatch_info(event));
                    found = 1;
                    false
                })
                .map_err(status_from_audio_error)?;
            Ok(found)
        })
        .unwrap_or(-1)
    })
}

/// Return 1 for a consumed event (even an empty meta-event), 0 if none is due,
/// 2 for a short buffer, or -1 on error. Short buffers receive required info
/// but leave the payload and all playback state untouched.
///
/// # Safety
/// `out` must hold `capacity` writable bytes, or be null for zero capacity.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_file_playback_read(
    id: u64,
    out: *mut u8,
    capacity: i32,
    info: Out<'_, FfiMidiFileDispatchInfo>,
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
        playback(id, |player| {
            let mut result = 0;
            let dispatch = player
                .pop_due_if(|event| {
                    info.write(dispatch_info(event));
                    let fits = out.len() >= payload(event.event.event).len();
                    result = if fits { 1 } else { 2 };
                    fits
                })
                .map_err(status_from_audio_error)?;
            if let Some(event) = dispatch {
                copy_payload(event.event.event, out);
            }
            Ok(result)
        })
        .unwrap_or(-1)
    })
}
