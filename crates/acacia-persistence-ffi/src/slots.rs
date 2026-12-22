use acacia_ffi_abi::{ArgError, Out, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::{WriteArgs, encode_slots, map_error, read_slot, save_system, write_output};

/// # Safety
///
/// `slot_ptr`, `data` and `thumbnail_pixels` are each null or point to
/// `slot_len`, `data_len` and `thumbnail_len` readable bytes.
/// `metadata_keys` and `metadata_values` are each null or point to
/// `metadata_count` pointers, each to a NUL-terminated UTF-8 string.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_save_write(
    slot_ptr: *const u8,
    slot_len: u32,
    data: *const u8,
    data_len: u32,
    data_version: i32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
    thumbnail_width: u32,
    thumbnail_height: u32,
    thumbnail_pixels: *const u8,
    thumbnail_len: u32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let slot = match unsafe { read_slot(slot_ptr, slot_len) } {
            Ok(slot) => slot,
            Err(status) => return status,
        };
        let args = WriteArgs {
            data,
            data_len,
            data_version,
            metadata_keys,
            metadata_values,
            metadata_count,
            thumbnail_width,
            thumbnail_height,
            thumbnail_pixels,
            thumbnail_len,
        };
        // SAFETY: C# passes the data, metadata and thumbnail as this
        // export's contract says.
        let payload = match unsafe { args.payload() } {
            Ok(payload) => payload,
            Err(status) => return status,
        };

        let saves = match save_system() {
            Ok(saves) => saves,
            Err(status) => return status,
        };
        match saves.write_raw(slot, payload) {
            Ok(_) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
}

/// # Safety
///
/// `slot_ptr` is null or points to `slot_len` readable bytes. `out_buf` is
/// null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_read(
    slot_ptr: *const u8,
    slot_len: u32,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
    out_data_version: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let slot = match unsafe { read_slot(slot_ptr, slot_len) } {
            Ok(slot) => slot,
            Err(status) => return status,
        };
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        if out_data_version.is_null() {
            return report("out_data_version", ArgError::Null { len: None });
        }

        let saves = match save_system() {
            Ok(saves) => saves,
            Err(status) => return status,
        };
        let document = match saves.read_raw(slot) {
            Ok(Some(document)) => document,
            Ok(None) => {
                set_last_error("save slot is empty");
                return StatusCode::ComponentNotFound;
            }
            Err(error) => return map_error(error),
        };

        out_data_version.write(document.data_version);
        write_output(&document.data, out, out_written)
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        let saves = match save_system() {
            Ok(saves) => saves,
            Err(status) => return status,
        };
        let slots = match saves.list_slots() {
            Ok(slots) => slots,
            Err(error) => return map_error(error),
        };
        write_output(&encode_slots(&slots), out, out_written)
    })
}

/// # Safety
///
/// `slot_ptr` is null or points to `slot_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_delete_slot(slot_ptr: *const u8, slot_len: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let slot = match unsafe { read_slot(slot_ptr, slot_len) } {
            Ok(slot) => slot,
            Err(status) => return status,
        };
        let saves = match save_system() {
            Ok(saves) => saves,
            Err(status) => return status,
        };
        match saves.delete_slot(slot) {
            Ok(()) => StatusCode::Ok,
            Err(error) => map_error(error),
        }
    })
}

/// # Safety
///
/// `slot_ptr` is null or points to `slot_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_exists(slot_ptr: *const u8, slot_len: u32, out_exists: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let slot = match unsafe { read_slot(slot_ptr, slot_len) } {
            Ok(slot) => slot,
            Err(status) => return status,
        };
        if out_exists.is_null() {
            return report("out_exists", ArgError::Null { len: None });
        }

        let saves = match save_system() {
            Ok(saves) => saves,
            Err(status) => return status,
        };
        let exists = match saves.exists(slot) {
            Ok(exists) => exists,
            Err(error) => return map_error(error),
        };
        out_exists.write(u8::from(exists));
        StatusCode::Ok
    })
}
