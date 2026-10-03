mod logs;
mod readings;
mod recordings;
mod replay;
pub use logs::*;
pub use readings::*;
pub use recordings::*;
pub use replay::*;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use acacia_scripting_core::abi::{self, In, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{
    FfiAudioCommandCaptureOptions, StatusCode, ffi::access::read_resource, handle_ids::alloc_handle,
};

use super::{status_from_audio_error, value};
use crate::{AudioCommandCapture, AudioCommandCaptureOptions, AudioState};

type Registry<T> = OnceLock<Mutex<BTreeMap<u64, Arc<T>>>>;
static CAPTURES: Registry<AudioCommandCapture> = OnceLock::new();

fn insert<T>(registry: &Registry<T>, value: T) -> u64 {
    let handle = alloc_handle();
    registry
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(handle, Arc::new(value));
    handle
}

fn get<T>(registry: &Registry<T>, handle: u64) -> Result<Arc<T>, StatusCode> {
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
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_start(
    options: In<'_, FfiAudioCommandCaptureOptions>,
    out: Out<'_, u64>,
) -> StatusCode {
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
    let result = read_resource::<AudioState, _>(|audio| audio.capture_commands(options))
        .and_then(|result| result.map_err(status_from_audio_error))
        .map(|capture| insert(&CAPTURES, capture));
    value::write(out, result)
}

/// Stops new submissions. Snapshot again after in-flight blocks and queued
/// receipts settle to obtain their final dispositions.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_stop(handle: u64) -> StatusCode {
    match get(&CAPTURES, handle) {
        Ok(capture) => {
            capture.stop();
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Writes an owned log handle for the capture's current state to `out`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_snapshot(
    handle: u64,
    out: Out<'_, u64>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    let result = get(&CAPTURES, handle).and_then(|capture| {
        let log = capture.snapshot();
        let bytes = serde_json::to_vec(&log).map_err(|error| value::invalid(&error.to_string()))?;
        Ok(insert(&logs::LOGS, bytes))
    });
    value::write(out, result)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_capture_release(handle: u64) -> StatusCode {
    match get(&CAPTURES, handle) {
        Ok(capture) => capture.stop(),
        Err(status) => return status,
    }
    release(&CAPTURES, handle)
}

#[cfg(test)]
#[path = "../tests/ffi_command_capture.rs"]
mod tests;
