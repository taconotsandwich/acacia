use std::sync::Mutex;

use crate::ffi_types::FfiAudioCommandReplayProgress;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, Out, SyncHandleTable};
use acacia_scripting_core::error_buffer::report;

use super::{Registry, entry_storage, get, insert, logs::LOGS, release, status_from_audio_error, value};
use acacia_audio_device::{AudioCommandCaptureLog, AudioCommandReplay};

static REPLAYS: Registry<Mutex<AudioCommandReplay>> = SyncHandleTable::new();

pub(super) fn with_replay<T>(
    handle: u64,
    operation: impl FnOnce(&mut AudioCommandReplay) -> Result<T, acacia_audio_core::AudioError>,
) -> Result<T, StatusCode> {
    let replay = get(&REPLAYS, handle)?;
    let mut replay = replay.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    operation(&mut replay).map_err(status_from_audio_error)
}

/// Creates independent offline replay. The log may be released afterward;
/// playback assets and a world are not required. Incomplete logs are rejected.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_create(memory: u64, log: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = crate::device::memory::resolve(memory).and_then(|memory| {
            let bytes = get(&LOGS, log)?;
            let storage = entry_storage::<Mutex<AudioCommandReplay>>(&memory).map_err(status_from_audio_error)?;
            let log: AudioCommandCaptureLog =
                serde_json::from_slice(bytes.as_slice()).map_err(|error| value::invalid(&error.to_string()))?;
            let replay = AudioCommandReplay::new(log, &memory).map_err(status_from_audio_error)?;
            insert(&REPLAYS, Mutex::new(replay), storage)
        });
        value::write(out, result)
    })
}

/// Writes the replay's position, length and format to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_get_progress(
    handle: u64,
    out: Out<'_, FfiAudioCommandReplayProgress>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        value::write(
            out,
            with_replay(handle, |replay| {
                Ok(FfiAudioCommandReplayProgress {
                    position_frames: replay.position_frames(),
                    total_frames: replay.total_frames(),
                    sample_rate: replay.sample_rate(),
                    channels: replay.channels(),
                    finished: u8::from(replay.is_finished()),
                })
            }),
        )
    })
}

/// Renders whole interleaved frames and zeroes the unused output suffix. A
/// render failure permanently stops replay. Pointer/length errors do not advance it.
/// # Safety
/// Samples must hold sample_count writable floats (null is allowed for zero),
/// disjoint from frames.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_replay_render(
    handle: u64,
    samples: *mut f32,
    sample_count: u32,
    frames: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `samples` as writable for `sample_count`
        // floats, as this export's contract states.
        let output = match unsafe { abi::slice_mut(samples, sample_count) } {
            Ok(output) => output,
            Err(err) => return report("samples", err),
        };
        if frames.is_null() {
            return report("frames", ArgError::Null { len: None });
        }
        let result = with_replay(handle, |replay| replay.render(output).map(|count| count as u32));
        value::write(frames, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_replay_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| release(&REPLAYS, handle))
}
