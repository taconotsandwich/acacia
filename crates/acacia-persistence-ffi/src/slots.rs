use acacia_scripting_core::abi::{ArgError, Out, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

use super::{ensure_save_system, map_error, read_metadata, write_output};

/// # Safety
///
/// `data` is null or points to `data_len` readable bytes. `metadata_keys` and
/// `metadata_values` are each null or point to `metadata_count` pointers, each
/// to a NUL-terminated UTF-8 string.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_write(
    slot_index: u32,
    data: *const u8,
    data_len: u32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `data` as `data_len` readable bytes.
        let data = match unsafe { slice(data, data_len) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        // SAFETY: C# passes `metadata_keys` as `metadata_count` readable string
        // pointers.
        let keys = match unsafe { slice(metadata_keys, metadata_count) } {
            Ok(keys) => keys,
            Err(err) => return report("metadata_keys", err),
        };
        // SAFETY: C# passes `metadata_values` as `metadata_count` readable string
        // pointers.
        let values = match unsafe { slice(metadata_values, metadata_count) } {
            Ok(values) => values,
            Err(err) => return report("metadata_values", err),
        };
        // SAFETY: C# passes every metadata key and value as null or as a
        // NUL-terminated string that outlives this call.
        let metadata = match unsafe { read_metadata(keys, values) } {
            Ok(metadata) => metadata,
            Err(status) => return status,
        };

        with_world_mut(|world| {
            let saves = match ensure_save_system(world) {
                Ok(saves) => saves,
                Err(status) => return status,
            };
            match saves.write_raw(slot_index, data.to_vec(), metadata) {
                Ok(_) => StatusCode::Ok,
                Err(error) => map_error(error),
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_read(
    slot_index: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
    out_schema_version: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        if out_schema_version.is_null() {
            return report("out_schema_version", ArgError::Null { len: None });
        }

        with_world_mut(|world| {
            let saves = match ensure_save_system(world) {
                Ok(saves) => saves,
                Err(status) => return status,
            };
            let document = match saves.read_raw(slot_index) {
                Ok(Some(document)) => document,
                Ok(None) => {
                    set_last_error("save slot is empty");
                    return StatusCode::ComponentNotFound;
                }
                Err(error) => return map_error(error),
            };

            out_schema_version.write(document.schema_version);
            write_output(&document.data, out, out_written)
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_list_slots(
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        with_world_mut(|world| {
            let saves = match ensure_save_system(world) {
                Ok(saves) => saves,
                Err(status) => return status,
            };
            let slots = match saves.list_slots() {
                Ok(slots) => slots,
                Err(error) => return map_error(error),
            };
            let encoded = match serde_json::to_vec(&slots) {
                Ok(encoded) => encoded,
                Err(error) => {
                    set_last_error(&format!("failed to serialize save slot list: {error}"));
                    return StatusCode::InternalError;
                }
            };
            write_output(&encoded, out, out_written)
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_delete_slot(slot_index: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_world_mut(|world| {
            let saves = match ensure_save_system(world) {
                Ok(saves) => saves,
                Err(status) => return status,
            };
            match saves.delete_slot(slot_index) {
                Ok(()) => StatusCode::Ok,
                Err(error) => map_error(error),
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_exists(slot_index: u32, out_exists: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_exists.is_null() {
            return report("out_exists", ArgError::Null { len: None });
        }

        with_world_mut(|world| {
            let saves = match ensure_save_system(world) {
                Ok(saves) => saves,
                Err(status) => return status,
            };
            let exists = match saves.exists(slot_index) {
                Ok(exists) => exists,
                Err(error) => return map_error(error),
            };
            out_exists.write(u8::from(exists));
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}
