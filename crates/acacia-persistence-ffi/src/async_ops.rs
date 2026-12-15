use acacia_core::{SaveDocument, SaveSlotInfo};
use acacia_scripting_core::abi::{ArgError, Out, copy_exact, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::handle_tables::AsyncOpTable;
use acacia_scripting_core::{StatusCode, report};
use acacia_storage::PersistenceError;

use super::{async_save_system, map_error_ref, read_metadata};

enum SaveAsyncResult {
    Write(Result<(), PersistenceError>),
    Read(Result<Option<SaveDocument>, PersistenceError>),
    List(Result<Vec<SaveSlotInfo>, PersistenceError>),
    Delete(Result<(), PersistenceError>),
    Exists(Result<bool, PersistenceError>),
}

static SAVE_ASYNC_OPS: AsyncOpTable<Option<SaveAsyncResult>> = AsyncOpTable::new();

pub(super) fn discard_all_save_async_ops() -> Result<(), String> {
    SAVE_ASYNC_OPS.try_clear("save async operation table")
}

fn start_save_async_op(work: impl FnOnce() -> SaveAsyncResult + Send + 'static) -> u64 {
    let handle = SAVE_ASYNC_OPS.insert(None);

    rayon::spawn(move || {
        let result = work();
        let _ = SAVE_ASYNC_OPS.with_mut(handle, |slot| {
            *slot = Some(result);
        });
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
    acacia_scripting_core::abi::guard(|| {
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

        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        let data = data.to_vec();
        start_save_async_op(move || SaveAsyncResult::Write(saves.write_raw(slot_index, data, metadata).map(|_| ())))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_read_async(slot_index: u32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(move || SaveAsyncResult::Read(saves.read_raw(slot_index)))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_list_slots_async() -> u64 {
    acacia_scripting_core::abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(move || SaveAsyncResult::List(saves.list_slots()))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_delete_slot_async(slot_index: u32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(move || SaveAsyncResult::Delete(saves.delete_slot(slot_index)))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_exists_async(slot_index: u32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(move || SaveAsyncResult::Exists(saves.exists(slot_index)))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_async_is_complete(handle: u64) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return 0;
        }

        SAVE_ASYNC_OPS
            .with_mut(handle, |result| result.is_some())
            .unwrap_or(false)
            .into()
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_async_dispose(handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if SAVE_ASYNC_OPS.remove(handle).is_some() {
            StatusCode::Ok
        } else {
            set_last_error("invalid save async operation handle");
            StatusCode::InvalidHandle
        }
    })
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
    acacia_scripting_core::abi::guard(|| {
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

        enum TakeOutcome {
            Ok {
                bytes: Vec<u8>,
                schema_version: u32,
                bool_value: u8,
            },
            RemoveWith(StatusCode),
            Keep(StatusCode),
        }

        let outcome = SAVE_ASYNC_OPS.with_mut(handle, |entry| {
            let Some(result) = entry.as_ref() else {
                set_last_error("save async operation is still pending");
                return TakeOutcome::Keep(StatusCode::InvalidArgument);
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
                    return TakeOutcome::RemoveWith(map_error_ref(error));
                }
                SaveAsyncResult::Read(Ok(None)) => {
                    set_last_error("save slot is empty");
                    return TakeOutcome::RemoveWith(StatusCode::ComponentNotFound);
                }
                SaveAsyncResult::Read(Ok(Some(document))) => {
                    schema_version = document.schema_version;
                    document.data.clone()
                }
                SaveAsyncResult::List(Ok(slots)) => match serde_json::to_vec(slots) {
                    Ok(encoded) => encoded,
                    Err(error) => {
                        set_last_error(&format!("failed to serialize save slot list: {error}"));
                        return TakeOutcome::RemoveWith(StatusCode::InternalError);
                    }
                },
                SaveAsyncResult::Exists(Ok(exists)) => {
                    bool_value = u8::from(*exists);
                    Vec::new()
                }
            };
            TakeOutcome::Ok {
                bytes,
                schema_version,
                bool_value,
            }
        });

        match outcome {
            None => {
                set_last_error("invalid save async operation handle");
                StatusCode::InvalidHandle
            }
            Some(TakeOutcome::Keep(status)) => status,
            Some(TakeOutcome::RemoveWith(status)) => {
                let _ = SAVE_ASYNC_OPS.remove(handle);
                status
            }
            Some(TakeOutcome::Ok {
                bytes,
                schema_version,
                bool_value,
            }) => {
                out_written.write(bytes.len() as u32);
                out_schema_version.write(schema_version);
                out_bool.write(bool_value);
                if copy_exact(out, &bytes).is_complete() {
                    let _ = SAVE_ASYNC_OPS.remove(handle);
                }
                StatusCode::Ok
            }
        }
    })
}
