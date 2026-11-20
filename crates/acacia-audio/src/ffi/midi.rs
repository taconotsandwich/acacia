use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, handle_ids::alloc_handle};

use super::{status_from_audio_error, value};
use crate::{MidiDecoder, MidiScheduler};

mod bank;
mod decoder;
mod devices;
mod file;
mod sampler;
mod scheduler;
pub use bank::*;
pub use decoder::*;
pub use devices::*;
pub use file::*;
pub use sampler::*;
pub use scheduler::*;

enum Entry {
    Decoder { decoder: MidiDecoder, limit: usize },
    Scheduler(MidiScheduler),
    Snapshot(devices::Snapshot),
    File(crate::MidiFile),
    Timeline(crate::MidiFileTimeline),
    Playback(crate::MidiFilePlayback),
    Bank(crate::MidiSampleBank),
    SamplerMonitor(crate::MidiSamplerMonitor),
}

static HANDLES: OnceLock<Mutex<BTreeMap<u64, Entry>>> = OnceLock::new();

fn handles() -> &'static Mutex<BTreeMap<u64, Entry>> {
    HANDLES.get_or_init(Mutex::default)
}

fn insert(entry: Entry) -> Result<u64, StatusCode> {
    let mut handles = handles()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if handles.len() >= 4096 {
        return Err(value::invalid(
            "release unused MIDI handles before creating more",
        ));
    }
    let id = alloc_handle();
    handles.insert(id, entry);
    Ok(id)
}

fn change<T>(
    id: u64,
    f: impl FnOnce(&mut Entry) -> Result<T, StatusCode>,
) -> Result<T, StatusCode> {
    let mut handles = handles()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(handles
        .get_mut(&id)
        .ok_or_else(|| value::invalid("unknown or released MIDI handle"))?)
}

/// The bytes of the MIDI message a script passed as `data`, borrowed without
/// a copy so the caller can reserve before it allocates.
fn message_bytes(data: Result<&[u8], ArgError>) -> Result<&[u8], StatusCode> {
    let data = data.map_err(|err| report("data", err))?;
    if data.len() > crate::MAX_MIDI_MESSAGE_BYTES {
        return Err(value::invalid("MIDI message exceeds one MiB"));
    }
    Ok(data)
}

/// # Safety
/// `data` must hold `length` readable bytes, or be null for zero length.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_midi_message_validate(
    data: *const u8,
    length: i32,
) -> StatusCode {
    // SAFETY: the caller promises `data` holds `length` readable bytes.
    let data = unsafe { abi::slice(data, length) };
    message_bytes(data)
        .and_then(|bytes| crate::midi::message::validate(bytes).map_err(status_from_audio_error))
        .map_or_else(|status| status, |_| StatusCode::Ok)
}

/// Release an owned MIDI handle other than a device connection. Timelines and
/// file playback retain their own references to the parsed file data.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_midi_release(id: u64) -> StatusCode {
    let removed = handles()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&id);
    if removed.is_some() {
        StatusCode::Ok
    } else {
        value::invalid("unknown or released MIDI handle")
    }
}
