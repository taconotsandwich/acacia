use acacia_scripting_core::abi::{self, ArgError, Out, SyncHandleTable};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::{
    StatusCode,
    ffi::access::{read_world, write_world},
};

use crate::value;
use acacia_audio_event::{MAX_AUDIO_LIVE_EDIT_BYTES, apply_audio_command_json, capture_audio_inspection};

const MAX_RETAINED_BYTES: usize = 64 * 1024 * 1024;
static SNAPSHOTS: SyncHandleTable<Vec<u8>> = SyncHandleTable::new();

fn retain_bytes(bytes: Vec<u8>) -> Result<u64, StatusCode> {
    SNAPSHOTS.with_table_mut(|snapshots| {
        if snapshots.len() >= 16 || snapshots.values().map(Vec::len).sum::<usize>() + bytes.len() > MAX_RETAINED_BYTES {
            set_last_error("release retained audio inspection snapshots before capturing more");
            return Err(StatusCode::PoolFull);
        }
        snapshots.insert(bytes).ok_or_else(|| {
            set_last_error("release retained audio inspection snapshots before capturing more");
            StatusCode::PoolFull
        })
    })
}

/// Captures an owned UTF-8 JSON snapshot on the control thread. The caller
/// releases it with acacia_audio_inspection_release. At most 16 snapshots and
/// 64 MiB can be retained; each snapshot is bounded to 16 MiB.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_inspection_capture(out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let result = (|| {
            let bytes = read_world(|world| match capture_audio_inspection(world) {
                Some((_, snapshot)) => snapshot.to_json().map_err(super::status_from_audio_error),
                None => Err(value::invalid("audio state or mixer not found")),
            })
            .ok_or_else(|| value::invalid("audio world not found"))??;
            retain_bytes(bytes)
        })();
        value::write(out, result)
    })
}

/// Applies one UTF-8 JSON `AudioLiveEdit` command on the control thread and
/// retains its JSON result under a handle read via `acacia_audio_inspection_read`
/// and released via `acacia_audio_inspection_release`.
/// # Safety
/// Data must contain `length` readable bytes; `out` must hold one writable handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_inspection_command(
    data: *const u8,
    length: u32,
    out: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let result = (|| {
            // SAFETY: the caller passes `data` as readable for `length` bytes, as
            // this export's contract states.
            let bytes = match unsafe { abi::slice(data, length) } {
                Ok(bytes) if !bytes.is_empty() && bytes.len() <= MAX_AUDIO_LIVE_EDIT_BYTES => bytes,
                Ok(_) => return Err(value::invalid("audio live edit is empty or oversized")),
                Err(err) => return Err(report("data", err)),
            };
            let encoded = write_world(|world| apply_audio_command_json(world, bytes))
                .ok_or_else(|| value::invalid("audio world not found"))?
                .map_err(|err| value::invalid(&err))?;
            retain_bytes(encoded)
        })();
        value::write(out, result)
    })
}

/// Returns the required UTF-8 JSON byte count, or -1 for an invalid handle.
/// An undersized destination is left untouched. Repeated reads are identical.
/// # Safety
/// A nonnull output must hold capacity writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_audio_inspection_read(handle: u64, out: *mut u8, capacity: u32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: the caller passes `out` as null or writable for `capacity`
        // bytes, as this export's contract states.
        let out = match unsafe { abi::query_out_slice(out, capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out", err);
                return -1;
            }
        };
        let Some(required) = SNAPSHOTS.with(handle, |bytes| abi::copy_exact(out, bytes).required as i32) else {
            value::invalid("unknown or released inspection");
            return -1;
        };
        required
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_inspection_release(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if SNAPSHOTS.remove(handle).is_some() {
            StatusCode::Ok
        } else {
            value::invalid("unknown or released inspection")
        }
    })
}
