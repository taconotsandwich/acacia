use acacia_ffi_abi::{ArgError, Out, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

use super::async_ops::track_options_write;
use super::{ensure_options, map_error, write_output};

/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_load(
    type_id: u64,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        with_world_mut(|world| {
            let options = match ensure_options(world) {
                Ok(options) => options,
                Err(status) => return status,
            };
            let data = match options.load_raw(type_id) {
                Ok(Some(data)) => data,
                Ok(None) => {
                    set_last_error("options type is not persisted");
                    return StatusCode::ComponentNotFound;
                }
                Err(error) => return map_error(error),
            };
            write_output(&data, out, out_written)
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Save the options of `type_id` and return the handle of the write that
/// carries them, which completes through the `acacia_save_async_*` exports.
/// Returns 0, with the error in the last-error buffer, when the save does not
/// start.
///
/// # Safety
///
/// `data` is null or points to `data_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_save(type_id: u64, data: *const u8, data_len: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `data` as `data_len` readable bytes.
        let data = match unsafe { slice(data, data_len) } {
            Ok(data) => data,
            Err(err) => {
                report("data", err);
                return 0;
            }
        };
        with_world_mut(|world| {
            let Ok(options) = ensure_options(world) else {
                return 0;
            };
            match options.save_raw_from_managed(type_id, data.to_vec()) {
                Ok(write) => track_options_write(write),
                Err(error) => {
                    map_error(error);
                    0
                }
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            0
        })
    })
}

/// # Safety
///
/// `out_type_ids` is null or points to `capacity` aligned writable `u64` entries.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_options_poll_changes(
    out_type_ids: *mut u64,
    capacity: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_type_ids` as `capacity` writable `u64` entries,
        // or null to query the pending count.
        let out = match unsafe { query_out_slice(out_type_ids, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_type_ids", err),
        };
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        with_world_mut(|world| {
            let options = match ensure_options(world) {
                Ok(options) => options,
                Err(status) => return status,
            };
            let (pending, drained) = options.drain_managed_changes(out.len());
            out_count.write(pending.len() as u32);
            if drained {
                for (slot, id) in out.iter_mut().zip(pending) {
                    slot.write(id);
                }
            }
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
