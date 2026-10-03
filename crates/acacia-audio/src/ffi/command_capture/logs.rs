use std::sync::OnceLock;

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::report;

use super::{Registry, get, insert, release, value};
use crate::AudioCommandCaptureLog;

pub(super) static LOGS: Registry<Vec<u8>> = OnceLock::new();

/// Imports the complete Rust capture JSON, preserving its bytes. Structural
/// decoding is checked here; replay creation also checks capture completeness
/// and the recorded runtime state. No playback world is required.
/// # Safety
/// Data must hold length readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_log_import(
    data: *const u8,
    length: u64,
    out: Out<'_, u64>,
) -> StatusCode {
    let out = match value::output(out) {
        Ok(out) => out,
        Err(status) => return status,
    };
    // SAFETY: the caller passes `data` as readable for `length` bytes, as this
    // export's contract states.
    let bytes = match unsafe { abi::slice(data, length) } {
        Ok(bytes) => bytes,
        Err(err) => return report("data", err),
    };
    if bytes.is_empty() {
        return value::invalid("command log data is empty");
    }
    if let Err(error) = serde_json::from_slice::<AudioCommandCaptureLog>(bytes) {
        return value::invalid(&error.to_string());
    }
    value::write(out, Ok(insert(&LOGS, bytes.to_vec())))
}

/// Writes the log's byte count to `out`.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_log_size(handle: u64, out: Out<'_, u64>) -> StatusCode {
    value::write(out, get(&LOGS, handle).map(|bytes| bytes.len() as u64))
}

/// Reads up to capacity bytes from an immutable owned log. Offset equal to the
/// log size returns zero; an offset beyond its end is rejected without writing.
/// # Safety
/// Out must hold capacity writable bytes (or be null when capacity is zero),
/// disjoint from read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_command_log_read(
    handle: u64,
    offset: u64,
    out: *mut u8,
    capacity: u32,
    read: Out<'_, u32>,
) -> StatusCode {
    // SAFETY: the caller passes `out` as writable for `capacity` bytes, as
    // this export's contract states.
    let out = match unsafe { abi::out_slice(out, capacity) } {
        Ok(out) => out,
        Err(err) => return report("out", err),
    };
    if read.is_null() {
        return report("read", ArgError::Null { len: None });
    }
    let result = get(&LOGS, handle).and_then(|bytes| {
        let source = usize::try_from(offset)
            .ok()
            .and_then(|offset| bytes.get(offset..))
            .ok_or_else(|| value::invalid("command log offset exceeds its length"))?;
        Ok(abi::copy_truncating(out, source).written as u32)
    });
    value::write(read, result)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_command_log_release(handle: u64) -> StatusCode {
    release(&LOGS, handle)
}
