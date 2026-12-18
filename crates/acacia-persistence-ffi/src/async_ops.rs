use acacia_core::{PersistenceError, SaveDocument, SaveSlotInfo, SaveTask};
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::handle_tables::AsyncOpTable;
use acacia_scripting_core::{StatusCode, report};

use super::{async_save_system, map_error_ref, read_metadata};

/// What a finished async save operation hands back.
enum SaveAsyncValue {
    /// A slot write, a slot delete or an options write.
    Done,
    Document(Option<SaveDocument>),
    Slots(Vec<SaveSlotInfo>),
    Exists(bool),
}

/// One operation behind a handle: the store's task until it finishes, then
/// its result, kept until C# takes it.
struct SaveAsyncOp {
    task: Option<SaveTask<SaveAsyncValue>>,
    result: Option<Result<SaveAsyncValue, PersistenceError>>,
}

impl SaveAsyncOp {
    fn result(&mut self) -> Option<&Result<SaveAsyncValue, PersistenceError>> {
        if let Some(task) = self.task.take() {
            match task.try_take() {
                Ok(result) => self.result = Some(result),
                Err(task) => self.task = Some(task),
            }
        }
        self.result.as_ref()
    }
}

static SAVE_ASYNC_OPS: AsyncOpTable<SaveAsyncOp> = AsyncOpTable::new();

pub(super) fn discard_all_save_async_ops() -> Result<(), String> {
    SAVE_ASYNC_OPS.try_clear("save async operation table")
}

/// Keep a running operation behind a new handle until C# takes its result.
fn track<T: Send + 'static>(task: SaveTask<T>, value: fn(T) -> SaveAsyncValue) -> u64 {
    SAVE_ASYNC_OPS.insert(SaveAsyncOp {
        task: Some(task.map(move |output| Ok(value(output)))),
        result: None,
    })
}

/// Keep the operation the store started behind a new handle. One the store
/// refused to start hands its error back through the handle, as one that
/// fails while it runs does.
fn start_save_async_op<T: Send + 'static>(
    started: Result<SaveTask<T>, PersistenceError>,
    value: fn(T) -> SaveAsyncValue,
) -> u64 {
    match started {
        Ok(task) => track(task, value),
        Err(error) => SAVE_ASYNC_OPS.insert(SaveAsyncOp {
            task: None,
            result: Some(Err(error)),
        }),
    }
}

/// Keep the options write that carries a save behind a new handle, which
/// C# completes, takes and disposes like a slot write's.
pub(super) fn track_options_write(write: SaveTask<()>) -> u64 {
    track(write, |()| SaveAsyncValue::Done)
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
    acacia_ffi_abi::guard(|| {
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

        start_save_async_op(saves.write_raw_async(slot_index, data.to_vec(), metadata), |()| {
            SaveAsyncValue::Done
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_read_async(slot_index: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(saves.read_raw_async(slot_index), SaveAsyncValue::Document)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_list_slots_async() -> u64 {
    acacia_ffi_abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(saves.list_slots_async(), SaveAsyncValue::Slots)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_delete_slot_async(slot_index: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(saves.delete_slot_async(slot_index), |()| SaveAsyncValue::Done)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_exists_async(slot_index: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        let saves = match async_save_system() {
            Some(saves) => saves,
            None => {
                set_last_error("persistence save system unavailable (no cached save system and no world pointer set)");
                return 0;
            }
        };

        start_save_async_op(saves.exists_async(slot_index), SaveAsyncValue::Exists)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_async_is_complete(handle: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return 0;
        }

        SAVE_ASYNC_OPS
            .with_mut(handle, |op| op.result().is_some())
            .unwrap_or(false)
            .into()
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_async_dispose(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
    acacia_ffi_abi::guard(|| {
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

        let outcome = SAVE_ASYNC_OPS.with_mut(handle, |op| {
            let Some(result) = op.result() else {
                set_last_error("save async operation is still pending");
                return TakeOutcome::Keep(StatusCode::InvalidArgument);
            };
            let mut schema_version = 0;
            let mut bool_value = 0;
            let bytes = match result {
                Ok(SaveAsyncValue::Done) => Vec::new(),
                Err(error) => {
                    return TakeOutcome::RemoveWith(map_error_ref(error));
                }
                Ok(SaveAsyncValue::Document(None)) => {
                    set_last_error("save slot is empty");
                    return TakeOutcome::RemoveWith(StatusCode::ComponentNotFound);
                }
                Ok(SaveAsyncValue::Document(Some(document))) => {
                    schema_version = document.schema_version;
                    document.data.clone()
                }
                Ok(SaveAsyncValue::Slots(slots)) => match serde_json::to_vec(slots) {
                    Ok(encoded) => encoded,
                    Err(error) => {
                        set_last_error(&format!("failed to serialize save slot list: {error}"));
                        return TakeOutcome::RemoveWith(StatusCode::InternalError);
                    }
                },
                Ok(SaveAsyncValue::Exists(exists)) => {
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
