use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use acacia_scripting_core::abi::{ArgError, Out, copy_exact, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use acacia_storage::{PersistenceError, SaveDocument, SaveSlotInfo};

use super::{async_manager, map_error_ref, read_metadata};

enum SaveAsyncResult {
    Write(Result<(), PersistenceError>),
    Read(Result<Option<SaveDocument>, PersistenceError>),
    List(Result<Vec<SaveSlotInfo>, PersistenceError>),
    Delete(Result<(), PersistenceError>),
    Exists(Result<bool, PersistenceError>),
}

struct SaveAsyncOperation {
    result: Option<SaveAsyncResult>,
}

fn save_async_ops() -> &'static Mutex<HashMap<u64, SaveAsyncOperation>> {
    static OPS: OnceLock<Mutex<HashMap<u64, SaveAsyncOperation>>> = OnceLock::new();
    OPS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub(super) fn discard_all_save_async_ops() -> Result<(), String> {
    save_async_ops()
        .lock()
        .map_err(|_| "save async operation table poisoned".to_string())?
        .clear();
    Ok(())
}

fn insert_pending_save_async_op() -> u64 {
    let handle = acacia_scripting_core::handle_ids::alloc_handle();
    save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .insert(handle, SaveAsyncOperation { result: None });
    handle
}

fn complete_save_async_op(handle: u64, result: SaveAsyncResult) {
    if let Some(operation) = save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .get_mut(&handle)
    {
        operation.result = Some(result);
    }
}

fn start_save_async_op(work: impl FnOnce() -> SaveAsyncResult + Send + 'static) -> u64 {
    let handle = insert_pending_save_async_op();

    rayon::spawn(move || {
        let result = work();
        complete_save_async_op(handle, result);
    });

    handle
}

/// # Safety
///
/// `data` is null or points to `data_len` readable bytes. `metadata_keys` and
/// `metadata_values` are each null or point to `metadata_count` pointers, each
/// to a NUL-terminated UTF-8 string.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_write_async(
    slot_index: u32,
    data: *const u8,
    data_len: u32,
    metadata_keys: *const *const u8,
    metadata_values: *const *const u8,
    metadata_count: u32,
) -> u64 {
    // SAFETY: C# passes `data` as `data_len` readable bytes.
    let data = match unsafe { slice(data, data_len) } {
        Ok(data) => data,
        Err(err) => {
            report("data", err);
            return 0;
        }
    };
    // SAFETY: C# passes `metadata_keys` as `metadata_count` readable string
    // pointers.
    let keys = match unsafe { slice(metadata_keys, metadata_count) } {
        Ok(keys) => keys,
        Err(err) => {
            report("metadata_keys", err);
            return 0;
        }
    };
    // SAFETY: C# passes `metadata_values` as `metadata_count` readable string
    // pointers.
    let values = match unsafe { slice(metadata_values, metadata_count) } {
        Ok(values) => values,
        Err(err) => {
            report("metadata_values", err);
            return 0;
        }
    };
    // SAFETY: C# passes every metadata key and value as null or as a
    // NUL-terminated string that outlives this call.
    let metadata = match unsafe { read_metadata(keys, values) } {
        Ok(metadata) => metadata,
        Err(_) => return 0,
    };

    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    let data = data.to_vec();
    start_save_async_op(move || {
        SaveAsyncResult::Write(manager.write_save(slot_index, data, metadata).map(|_| ()))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_read_async(slot_index: u32) -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::Read(manager.read_save(slot_index)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_list_slots_async() -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::List(manager.list_save_slots()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_delete_async(slot_index: u32) -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::Delete(manager.delete_save(slot_index)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_exists_async(slot_index: u32) -> u64 {
    let manager = match async_manager() {
        Some(manager) => manager,
        None => {
            set_last_error(
                "persistence manager unavailable (no cached manager and no world pointer set)",
            );
            return 0;
        }
    };

    start_save_async_op(move || SaveAsyncResult::Exists(manager.save_exists(slot_index)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_async_is_complete(handle: u64) -> u8 {
    if handle == 0 {
        return 0;
    }

    save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .get(&handle)
        .and_then(|operation| operation.result.as_ref())
        .is_some()
        .into()
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_async_dispose(handle: u64) -> StatusCode {
    if save_async_ops()
        .lock()
        .expect("save async operation table poisoned")
        .remove(&handle)
        .is_some()
    {
        StatusCode::Ok
    } else {
        set_last_error("invalid save async operation handle");
        StatusCode::InvalidHandle
    }
}

/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_async_take(
    handle: u64,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
    out_schema_version: Out<'_, u32>,
    out_bool: Out<'_, u8>,
) -> StatusCode {
    // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
    // query the size.
    let out = match unsafe { query_out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
    if out_written.is_null() {
        return report("out_written", ArgError::Null { len: None });
    }
    if out_schema_version.is_null() {
        return report("out_schema_version", ArgError::Null { len: None });
    }
    if out_bool.is_null() {
        return report("out_bool", ArgError::Null { len: None });
    }

    let mut ops = save_async_ops()
        .lock()
        .expect("save async operation table poisoned");

    let Some(operation) = ops.get(&handle) else {
        set_last_error("invalid save async operation handle");
        return StatusCode::InvalidHandle;
    };
    let Some(result) = operation.result.as_ref() else {
        set_last_error("save async operation is still pending");
        return StatusCode::InvalidArgument;
    };

    let mut schema_version = 0;
    let mut bool_value = 0;
    let bytes = match result {
        SaveAsyncResult::Write(Ok(())) | SaveAsyncResult::Delete(Ok(())) => Vec::new(),
        SaveAsyncResult::Write(Err(error))
        | SaveAsyncResult::List(Err(error))
        | SaveAsyncResult::Delete(Err(error))
        | SaveAsyncResult::Exists(Err(error))
        | SaveAsyncResult::Read(Err(error)) => {
            let status = map_error_ref(error);
            ops.remove(&handle);
            return status;
        }
        SaveAsyncResult::Read(Ok(None)) => {
            set_last_error("save slot is empty");
            ops.remove(&handle);
            return StatusCode::ComponentNotFound;
        }
        SaveAsyncResult::Read(Ok(Some(document))) => {
            schema_version = document.schema_version;
            document.data.clone()
        }
        SaveAsyncResult::List(Ok(slots)) => match serde_json::to_vec(slots) {
            Ok(encoded) => encoded,
            Err(error) => {
                set_last_error(&format!("failed to serialize save slot list: {error}"));
                ops.remove(&handle);
                return StatusCode::InternalError;
            }
        },
        SaveAsyncResult::Exists(Ok(exists)) => {
            bool_value = u8::from(*exists);
            Vec::new()
        }
    };

    out_written.write(bytes.len() as u32);
    out_schema_version.write(schema_version);
    out_bool.write(bool_value);

    if !copy_exact(out, &bytes).is_complete() {
        return StatusCode::Ok;
    }

    ops.remove(&handle);
    StatusCode::Ok
}
