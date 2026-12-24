use acacia_core::{PersistenceError, SaveDocument, SaveSlotInfo, SaveTask};
use acacia_ffi_abi::{ArgError, Out, SyncHandleTable, copy_exact, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::{WriteArgs, encode_slots, map_error_ref, read_slot, save_system};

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

static SAVE_ASYNC_OPS: SyncHandleTable<SaveAsyncOp> = SyncHandleTable::new();

pub(super) fn discard_all_save_async_ops() {
    SAVE_ASYNC_OPS.with_table_mut(|ops| ops.retain(|_| false));
}

/// Put `op` behind a new handle, or return 0 when none is left.
fn keep(op: SaveAsyncOp) -> u64 {
    SAVE_ASYNC_OPS.insert_or_error(op, "every save operation handle is in use")
}

/// Keep a running operation behind a new handle until C# takes its result.
fn track<T: Send + 'static>(task: SaveTask<T>, value: fn(T) -> SaveAsyncValue) -> u64 {
    keep(SaveAsyncOp {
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
        Err(error) => keep(SaveAsyncOp {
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
/// `slot_ptr`, `data` and `thumbnail_pixels` are each null or point to
/// `slot_len`, `data_len` and `thumbnail_len` readable bytes.
/// `metadata_keys` and `metadata_values` are each null or point to
/// `metadata_count` pointers, each to a NUL-terminated UTF-8 string.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_save_write_async(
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
) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let Ok(slot) = (unsafe { read_slot(slot_ptr, slot_len) }) else {
            return 0;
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
        let Ok(payload) = (unsafe { args.payload() }) else {
            return 0;
        };

        let Ok(saves) = save_system() else {
            return 0;
        };

        start_save_async_op(saves.write_raw_async(slot, payload), |()| SaveAsyncValue::Done)
    })
}

/// # Safety
///
/// `slot_ptr` is null or points to `slot_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_read_async(slot_ptr: *const u8, slot_len: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let Ok(slot) = (unsafe { read_slot(slot_ptr, slot_len) }) else {
            return 0;
        };
        let Ok(saves) = save_system() else {
            return 0;
        };

        start_save_async_op(saves.read_raw_async(slot), SaveAsyncValue::Document)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_save_list_slots_async() -> u64 {
    acacia_ffi_abi::guard(|| {
        let Ok(saves) = save_system() else {
            return 0;
        };

        start_save_async_op(saves.list_slots_async(), SaveAsyncValue::Slots)
    })
}

/// # Safety
///
/// `slot_ptr` is null or points to `slot_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_delete_slot_async(slot_ptr: *const u8, slot_len: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let Ok(slot) = (unsafe { read_slot(slot_ptr, slot_len) }) else {
            return 0;
        };
        let Ok(saves) = save_system() else {
            return 0;
        };

        start_save_async_op(saves.delete_slot_async(slot), |()| SaveAsyncValue::Done)
    })
}

/// # Safety
///
/// `slot_ptr` is null or points to `slot_len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_save_exists_async(slot_ptr: *const u8, slot_len: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `slot_ptr` as `slot_len` readable bytes.
        let Ok(slot) = (unsafe { read_slot(slot_ptr, slot_len) }) else {
            return 0;
        };
        let Ok(saves) = save_system() else {
            return 0;
        };

        start_save_async_op(saves.exists_async(slot), SaveAsyncValue::Exists)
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
    out_data_version: Out<'_, i32>,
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
        if out_data_version.is_null() {
            return report("out_data_version", ArgError::Null { len: None });
        }
        if out_bool.is_null() {
            return report("out_bool", ArgError::Null { len: None });
        }

        enum TakeOutcome {
            Ok {
                bytes: Vec<u8>,
                data_version: i32,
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
            let mut data_version = 0;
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
                    data_version = document.data_version;
                    document.data.clone()
                }
                Ok(SaveAsyncValue::Slots(slots)) => encode_slots(slots),
                Ok(SaveAsyncValue::Exists(exists)) => {
                    bool_value = u8::from(*exists);
                    Vec::new()
                }
            };
            TakeOutcome::Ok {
                bytes,
                data_version,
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
                data_version,
                bool_value,
            }) => {
                out_written.write(bytes.len() as u32);
                out_data_version.write(data_version);
                out_bool.write(bool_value);
                if copy_exact(out, &bytes).is_complete() {
                    let _ = SAVE_ASYNC_OPS.remove(handle);
                }
                StatusCode::Ok
            }
        }
    })
}
