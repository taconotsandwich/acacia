use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, handle_ids::alloc_handle};

use super::status_from_audio_error;
use crate::MidiScheduler;
use acacia_audio_core::ffi::value;
use acacia_audio_mixer::midi::decoder::MidiDecoder;

pub mod bank;

pub mod decoder;

pub mod devices;

pub mod file;

pub mod sampler;

pub mod scheduler;
pub use bank::acacia_audio_midi_articulation_validate;
pub use bank::acacia_audio_midi_bank_create;
pub use bank::acacia_audio_midi_bank_find;
pub use bank::acacia_audio_midi_bank_from_dls;
pub use bank::acacia_audio_midi_bank_info;
pub use bank::acacia_audio_midi_bank_instrument;
pub use bank::acacia_audio_midi_bank_instrument_name;
pub use bank::acacia_audio_midi_bank_region;
pub use bank::acacia_audio_midi_bank_sample;
pub use decoder::acacia_audio_midi_decoder_create;
pub use decoder::acacia_audio_midi_decoder_read;
pub use decoder::acacia_audio_midi_decoder_reset;
pub use decoder::acacia_audio_midi_decoder_status;
pub use devices::acacia_audio_midi_access_error;
pub use devices::acacia_audio_midi_access_snapshot;
pub use devices::acacia_audio_midi_device_close;
pub use devices::acacia_audio_midi_device_release;
pub use devices::acacia_audio_midi_device_text;
pub use devices::acacia_audio_midi_input_next_bytes;
pub use devices::acacia_audio_midi_input_open;
pub use devices::acacia_audio_midi_input_read;
pub use devices::acacia_audio_midi_input_status;
pub use devices::acacia_audio_midi_output_cancel;
pub use devices::acacia_audio_midi_output_clear;
pub use devices::acacia_audio_midi_output_open;
pub use devices::acacia_audio_midi_output_schedule;
pub use devices::acacia_audio_midi_output_send;
pub use devices::acacia_audio_midi_output_status;
pub use devices::acacia_audio_midi_port_text;
pub use devices::acacia_audio_midi_ports_snapshot;
pub use devices::acacia_audio_midi_request_access;
pub use file::acacia_audio_midi_file_event;
pub use file::acacia_audio_midi_file_info;
pub use file::acacia_audio_midi_file_parse;
pub use file::acacia_audio_midi_file_playback_create;
pub use file::acacia_audio_midi_file_playback_loop;
pub use file::acacia_audio_midi_file_playback_pause;
pub use file::acacia_audio_midi_file_playback_peek;
pub use file::acacia_audio_midi_file_playback_read;
pub use file::acacia_audio_midi_file_playback_seek;
pub use file::acacia_audio_midi_file_playback_status;
pub use file::acacia_audio_midi_file_playback_stop;
pub use file::acacia_audio_midi_file_playback_timeline;
pub use file::acacia_audio_midi_file_timeline_create;
pub use file::acacia_audio_midi_file_timeline_event;
pub use file::acacia_audio_midi_file_timeline_info;
pub use file::acacia_audio_midi_file_track_info;
pub use sampler::acacia_audio_midi_monitor_read;
pub use sampler::acacia_audio_play_midi;
pub use sampler::acacia_audio_play_midi_at;
pub use sampler::acacia_audio_play_midi_attached;
pub use sampler::acacia_audio_voice_clear_midi_messages;
pub use sampler::acacia_audio_voice_get_midi_sampler;
pub use sampler::acacia_audio_voice_midi_monitor_create;
pub use sampler::acacia_audio_voice_seek_midi;
pub use sampler::acacia_audio_voice_send_midi;
pub use sampler::acacia_audio_voice_set_midi_looping;
pub use scheduler::acacia_audio_midi_scheduler_cancel;
pub use scheduler::acacia_audio_midi_scheduler_clear;
pub use scheduler::acacia_audio_midi_scheduler_create;
pub use scheduler::acacia_audio_midi_scheduler_read;
pub use scheduler::acacia_audio_midi_scheduler_schedule;
pub use scheduler::acacia_audio_midi_scheduler_status;
test_access! {

enum Entry {
    Decoder { decoder: MidiDecoder, limit: usize },
    Scheduler(MidiScheduler),
    Snapshot(devices::Snapshot),
    File(acacia_audio_mixer::midi::file::MidiFile),
    Timeline(acacia_audio_mixer::midi::file::MidiFileTimeline),
    Playback(crate::MidiFilePlayback),
    Bank(acacia_audio_mixer::midi::bank::MidiSampleBank),
    SamplerMonitor(acacia_audio_mixer::midi::sampler::MidiSamplerMonitor),
}
}

static HANDLES: OnceLock<Mutex<BTreeMap<u64, Entry>>> = OnceLock::new();

fn handles() -> &'static Mutex<BTreeMap<u64, Entry>> {
    HANDLES.get_or_init(Mutex::default)
}
test_access! {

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
    if data.len() > acacia_audio_mixer::midi::message::MAX_MIDI_MESSAGE_BYTES {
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
        .and_then(|bytes| {
            acacia_audio_mixer::midi::message::validate(bytes).map_err(status_from_audio_error)
        })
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
