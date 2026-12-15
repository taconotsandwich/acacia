use acacia_audio_capture_api::AudioCommandCaptureInternal;
use acacia_audio_core::memory::AudioMemoryInternal;

pub mod logs;

pub mod readings;

pub mod recordings;

pub mod replay;
pub use logs::{
    acacia_audio_command_log_import, acacia_audio_command_log_read, acacia_audio_command_log_release,
    acacia_audio_command_log_size,
};
pub use readings::{
    acacia_audio_command_replay_get_envelope, acacia_audio_command_replay_get_loudness,
    acacia_audio_command_replay_get_onset, acacia_audio_command_replay_poll_onset,
    acacia_audio_command_replay_read_constant_q, acacia_audio_command_replay_read_loudness_histogram,
    acacia_audio_command_replay_read_spectrum,
};
pub use recordings::{
    acacia_audio_command_replay_export_capture, acacia_audio_command_replay_get_pcm_format,
    acacia_audio_command_replay_get_pcm_status, acacia_audio_command_replay_get_recording_status,
    acacia_audio_command_replay_read_pcm, acacia_audio_command_replay_take_recording,
};
pub use replay::{
    acacia_audio_command_replay_create, acacia_audio_command_replay_get_progress, acacia_audio_command_replay_release,
    acacia_audio_command_replay_render,
};

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::ffi_types::FfiAudioCommandCaptureOptions;
use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{StatusCode, ffi::access::read_resource, handle_ids::alloc_handle};

use super::status_from_audio_error;
use crate::value;
use acacia_audio_capture_api::AudioCommandCaptureOptions;
use acacia_audio_device::{AudioCommandCapture, AudioState};
pub(crate) type Registry<T> = OnceLock<Mutex<BTreeMap<u64, Arc<Registered<T>>>>>;
pub(crate) struct Registered<T> {
    value: T,
    _storage: acacia_audio_core::memory::MemoryReservation,
}

impl<T> std::ops::Deref for Registered<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

fn entry_storage<T>(
    memory: &acacia_audio_core::AudioMemory,
) -> Result<acacia_audio_core::memory::MemoryReservation, acacia_audio_core::AudioError> {
    // Admit the owned value and registry payload. BTreeMap allocator bookkeeping
    // is separate from these engine-owned bytes.
    let bytes =
        acacia_audio_core::memory::arc_storage_bytes::<Registered<T>>() + size_of::<(u64, Arc<Registered<T>>)>();
    memory.reserve(acacia_audio_core::AudioMemoryCategory::Dsp, bytes as u64)
}
static CAPTURES: Registry<AudioCommandCapture> = OnceLock::new();
pub(crate) fn insert<T>(
    registry: &Registry<T>,
    value: T,
    storage: acacia_audio_core::memory::MemoryReservation,
) -> u64 {
    let handle = alloc_handle();
    registry
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(
            handle,
            Arc::new(Registered {
                value,
                _storage: storage,
            }),
        );
    handle
}

fn get<T>(registry: &Registry<T>, handle: u64) -> Result<Arc<Registered<T>>, StatusCode> {
    registry
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&handle)
        .cloned()
        .ok_or_else(|| value::invalid("unknown or released audio command handle"))
}

fn release<T>(registry: &Registry<T>, handle: u64) -> StatusCode {
    let removed = registry
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&handle);
    if removed.is_some() {
        StatusCode::Ok
    } else {
        value::invalid("unknown or released audio command handle")
    }
}

/// Starts capture on the current runtime. Release stops capture; existing log
/// snapshots have independent ownership. Only one capture can record at a time.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_start(
    options: In<'_, FfiAudioCommandCaptureOptions>,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let options = match abi::required(options) {
            Ok(options) => options,
            Err(err) => return report("options", err),
        };
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let options = AudioCommandCaptureOptions {
            max_checkpoint_bytes: options.max_checkpoint_bytes as usize,
            max_input_bytes: options.max_input_bytes as usize,
            max_commands: options.max_commands as usize,
            max_payload_bytes: options.max_payload_bytes as usize,
            max_render_blocks: options.max_render_blocks as usize,
        };
        let result = read_resource::<AudioState, _>(|audio| {
            let storage = entry_storage::<AudioCommandCapture>(&audio.memory())?;
            let capture = audio.capture_commands(options)?;
            Ok(insert(&CAPTURES, capture, storage))
        })
        .and_then(|result: Result<_, acacia_audio_core::AudioError>| result.map_err(status_from_audio_error));
        value::write(out, result)
    })
}

/// Stops new submissions. Snapshot again after in-flight blocks and queued
/// receipts settle to obtain their final dispositions.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_stop(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| match get(&CAPTURES, handle) {
        Ok(capture) => {
            capture.stop();
            StatusCode::Ok
        }
        Err(status) => status,
    })
}

/// Writes an owned log handle for the capture's current state to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_snapshot(handle: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        let result = get(&CAPTURES, handle).and_then(|capture| {
            let memory = capture.memory();
            let storage =
                entry_storage::<acacia_audio_capture_api::JsonStorage>(memory).map_err(status_from_audio_error)?;
            let log = capture.snapshot();
            let bytes = acacia_audio_capture_api::JsonStorage::encode(&log, isize::MAX as usize, memory)
                .map_err(status_from_audio_error)?;
            Ok(insert(&logs::LOGS, bytes, storage))
        });
        value::write(out, result)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match get(&CAPTURES, handle) {
            Ok(capture) => capture.stop(),
            Err(status) => return status,
        }
        release(&CAPTURES, handle)
    })
}

#[cfg(test)]
#[path = "../tests/device/ffi_command_capture.rs"]
pub(crate) mod tests;
