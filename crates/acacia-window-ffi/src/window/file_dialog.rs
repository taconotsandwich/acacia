//! Native open and save file dialogs for C#: each dialog is a window task
//! behind a handle in a process-wide [`SyncHandleTable`], polled, taken, and
//! disposed without requiring a bound world on disposal.
//!
//! Options and returned paths cross the C ABI as length-prefixed UTF-8 byte
//! slices (never NUL-terminated strings).

use acacia_core::{Task, WindowId};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, SyncHandleTable, copy_exact, query_out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::{StatusCode, report};
use acacia_window::engine::{check_file_dialog_options, open_window_file_dialog, save_window_file_dialog};
use acacia_window::{FileDialogFilter, FileDialogOptions, WindowError};

use super::{FFI_ERROR_BOOL, window_error_status};

const INVALID_HANDLE: &str = "invalid window file dialog operation handle";
const MAX_FILTERS: usize = 256;
const MAX_EXTENSIONS_PER_FILTER: usize = 256;

type DialogResult = Result<Option<Vec<String>>, WindowError>;

pub(crate) struct FileDialogAsyncOp {
    task: Option<Task<Option<Vec<String>>, WindowError>>,
    result: Option<DialogResult>,
}

impl FileDialogAsyncOp {
    fn result(&mut self) -> Option<&DialogResult> {
        if let Some(task) = self.task.take() {
            match task.try_take() {
                Ok(result) => self.result = Some(result),
                Err(task) => self.task = Some(task),
            }
        }
        self.result.as_ref()
    }
}

/// Thread-safe handle table for in-flight C# file dialog operations. Disposal
/// touches only this table and never requires a bound script world, so CLR
/// finalizer threads can release abandoned handles safely.
static FILE_DIALOG_ASYNC_OPS: SyncHandleTable<FileDialogAsyncOp> = SyncHandleTable::new();

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn read_u8(&mut self) -> Result<u8, &'static str> {
        let byte = *self.bytes.get(self.offset).ok_or("truncated file dialog options")?;
        self.offset += 1;
        Ok(byte)
    }

    fn read_u32(&mut self) -> Result<u32, &'static str> {
        let end = self.offset.checked_add(4).ok_or("truncated file dialog options")?;
        let chunk = self
            .bytes
            .get(self.offset..end)
            .ok_or("truncated file dialog options")?;
        self.offset = end;
        Ok(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
    }

    fn read_utf8(&mut self) -> Result<String, &'static str> {
        let len = self.read_u32()? as usize;
        let end = self.offset.checked_add(len).ok_or("truncated file dialog options")?;
        let chunk = self
            .bytes
            .get(self.offset..end)
            .ok_or("truncated file dialog options")?;
        self.offset = end;
        std::str::from_utf8(chunk)
            .map(str::to_owned)
            .map_err(|_| "file dialog options contain invalid UTF-8")
    }

    fn read_optional_utf8(&mut self) -> Result<Option<String>, &'static str> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_utf8().map(Some),
            _ => Err("file dialog option presence flag must be 0 or 1"),
        }
    }

    fn is_empty(&self) -> bool {
        self.offset == self.bytes.len()
    }
}

pub(crate) fn decode_options(bytes: &[u8]) -> Result<FileDialogOptions, &'static str> {
    if bytes.is_empty() {
        return Ok(FileDialogOptions::default());
    }
    let mut cursor = Cursor::new(bytes);
    let flags = cursor.read_u8()?;
    if flags & !1 != 0 {
        return Err("file dialog options flags contain unknown bits");
    }
    let allow_multiple = (flags & 1) != 0;
    let title = cursor.read_optional_utf8()?;
    let directory = cursor.read_optional_utf8()?;
    let default_name = cursor.read_optional_utf8()?;
    let filter_count = cursor.read_u32()? as usize;
    if filter_count > MAX_FILTERS {
        return Err("file dialog options exceed maximum filter count");
    }
    let mut filters = Vec::with_capacity(filter_count);
    for _ in 0..filter_count {
        let name = cursor.read_utf8()?;
        let ext_count = cursor.read_u32()? as usize;
        if ext_count > MAX_EXTENSIONS_PER_FILTER {
            return Err("file dialog filter exceeds maximum extension count");
        }
        let mut extensions = Vec::with_capacity(ext_count);
        for _ in 0..ext_count {
            extensions.push(cursor.read_utf8()?);
        }
        filters.push(FileDialogFilter::new(name, extensions));
    }
    if !cursor.is_empty() {
        return Err("file dialog options contain unexpected trailing bytes");
    }
    let mut options = FileDialogOptions::default()
        .with_filters(filters)
        .with_allow_multiple(allow_multiple);
    options.title = title;
    options.directory = directory;
    options.default_name = default_name;
    Ok(options)
}

/// Encode selected paths as `[u32 count][u32 len, utf8 bytes]...` (little-endian,
/// never NUL-terminated).
fn encode_paths(paths: &[String]) -> Option<Vec<u8>> {
    let count = u32::try_from(paths.len()).ok()?;
    let mut total = 4usize;
    for path in paths {
        let len = u32::try_from(path.len()).ok()? as usize;
        total = total.checked_add(4)?.checked_add(len)?;
    }
    let _ = u32::try_from(total).ok()?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&count.to_le_bytes());
    for path in paths {
        out.extend_from_slice(&(path.len() as u32).to_le_bytes());
        out.extend_from_slice(path.as_bytes());
    }
    Some(out)
}

pub(crate) unsafe fn start_file_dialog_op_with_insert(
    window_id: WindowId,
    options_ptr: *const u8,
    options_len: i32,
    out_handle: Out<'_, u64>,
    begin: impl FnOnce(&mut World, FileDialogOptions) -> Result<Task<Option<Vec<String>>, WindowError>, WindowError>,
    insert: impl FnOnce(FileDialogAsyncOp) -> u64,
) -> StatusCode {
    if out_handle.is_null() {
        return report("out_handle", ArgError::Null { len: None });
    }
    // SAFETY: Caller guarantees `options_ptr` points to `options_len` readable
    // bytes unless `options_len == 0`.
    let raw = match unsafe { slice(options_ptr, options_len) } {
        Ok(bytes) => bytes,
        Err(err) => return report("options_ptr", err),
    };
    let options = match decode_options(raw) {
        Ok(options) => options,
        Err(message) => {
            set_last_error(message);
            return StatusCode::InvalidArgument;
        }
    };
    if let Err(error) = check_file_dialog_options(&options) {
        return window_error_status(&error);
    }
    match write_world(|world| {
        let task = match begin(world, options) {
            Ok(task) => task,
            Err(error) => return Err(Some(error)),
        };
        let handle = insert(FileDialogAsyncOp {
            task: Some(task),
            result: None,
        });
        if handle == 0 {
            if let Some(mut dialogs) = world.get_resource_mut::<acacia_window::WindowFileDialogs>() {
                dialogs.cancel_active(window_id);
            }
            return Err(None);
        }
        Ok(handle)
    }) {
        Some(Ok(handle)) => {
            out_handle.write(handle);
            StatusCode::Ok
        }
        Some(Err(Some(error))) => window_error_status(&error),
        Some(Err(None)) => StatusCode::InternalError,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

unsafe fn start_file_dialog_op(
    window_id: WindowId,
    options_ptr: *const u8,
    options_len: i32,
    out_handle: Out<'_, u64>,
    begin: impl FnOnce(&mut World, FileDialogOptions) -> Result<Task<Option<Vec<String>>, WindowError>, WindowError>,
) -> StatusCode {
    // SAFETY: Forwarded from caller's safety contract.
    unsafe {
        start_file_dialog_op_with_insert(window_id, options_ptr, options_len, out_handle, begin, |op| {
            FILE_DIALOG_ASYNC_OPS.insert_or_error(op, "every window file dialog operation handle is in use")
        })
    }
}

/// Begin an open file dialog over `window_id` and write its async handle to
/// `out_handle`.
///
/// # Safety
///
/// `options_ptr` must point to `options_len` readable bytes unless
/// `options_len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_open_file_dialog_async_by_id(
    window_id: u64,
    options_ptr: *const u8,
    options_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = acacia_core::engine::window_id_from_raw(window_id);
        // SAFETY: Forwarded from the export's safety contract.
        unsafe {
            start_file_dialog_op(id, options_ptr, options_len, out_handle, |world, options| {
                open_window_file_dialog(world, id, options)
            })
        }
    })
}

/// Begin a save file dialog over `window_id` and write its async handle to
/// `out_handle`.
///
/// # Safety
///
/// `options_ptr` must point to `options_len` readable bytes unless
/// `options_len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_save_file_dialog_async_by_id(
    window_id: u64,
    options_ptr: *const u8,
    options_len: i32,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = acacia_core::engine::window_id_from_raw(window_id);
        // SAFETY: Forwarded from the export's safety contract.
        unsafe {
            start_file_dialog_op(id, options_ptr, options_len, out_handle, |world, options| {
                let task = save_window_file_dialog(world, id, options)?;
                Ok(task.map(|path| Ok(path.map(|path| vec![path]))))
            })
        }
    })
}

/// Return 1 once the file dialog operation has ended, 0 while waiting, or 255
/// with the last error set when `handle` is unknown.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_file_dialog_async_is_complete(handle: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        FILE_DIALOG_ASYNC_OPS
            .with_mut(handle, |op| u8::from(op.result().is_some()))
            .unwrap_or_else(|| {
                set_last_error(INVALID_HANDLE);
                FFI_ERROR_BOOL
            })
    })
}

/// Take the result of a completed file dialog operation. Writes 0 to
/// `out_written` when the user dismissed the dialog, or encodes selected paths
/// as `[u32 count][u32 len, utf8 bytes]...`. Releases the handle once copied,
/// when dismissed, or on error.
///
/// # Safety
///
/// `out_buf` must be null or point to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_file_dialog_async_take(
    handle: u64,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller passes null for size query or `buf_len` writable bytes.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        if out_written.is_null() {
            return report("out_written", ArgError::Null { len: None });
        }

        enum TakeOutcome {
            Dismissed,
            Taken(u32),
            TooSmall(u32),
            Failed(StatusCode),
            Pending,
        }

        let outcome = FILE_DIALOG_ASYNC_OPS.with_mut(handle, |op| match op.result() {
            None => TakeOutcome::Pending,
            Some(Err(error)) => TakeOutcome::Failed(window_error_status(error)),
            Some(Ok(None)) => TakeOutcome::Dismissed,
            Some(Ok(Some(paths))) => match encode_paths(paths) {
                Some(encoded) => {
                    let required = encoded.len() as u32;
                    if copy_exact(out, &encoded).is_complete() {
                        TakeOutcome::Taken(required)
                    } else {
                        TakeOutcome::TooSmall(required)
                    }
                }
                None => {
                    set_last_error("file dialog path payload exceeds buffer limit");
                    TakeOutcome::Failed(StatusCode::InternalError)
                }
            },
        });

        match outcome {
            None => {
                set_last_error(INVALID_HANDLE);
                StatusCode::InvalidHandle
            }
            Some(TakeOutcome::Pending) => {
                set_last_error("window file dialog operation is still pending");
                StatusCode::InvalidArgument
            }
            Some(TakeOutcome::Failed(status)) => {
                let _ = FILE_DIALOG_ASYNC_OPS.remove(handle);
                status
            }
            Some(TakeOutcome::Dismissed) => {
                let _ = FILE_DIALOG_ASYNC_OPS.remove(handle);
                out_written.write(0);
                StatusCode::Ok
            }
            Some(TakeOutcome::TooSmall(required)) => {
                out_written.write(required);
                StatusCode::Ok
            }
            Some(TakeOutcome::Taken(written)) => {
                let _ = FILE_DIALOG_ASYNC_OPS.remove(handle);
                out_written.write(written);
                StatusCode::Ok
            }
        }
    })
}

/// Release a file dialog operation handle without requiring a bound script
/// world. Safe to invoke from CLR finalizer threads even after world teardown.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_file_dialog_async_dispose(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if FILE_DIALOG_ASYNC_OPS.remove(handle).is_some() {
            StatusCode::Ok
        } else {
            set_last_error(INVALID_HANDLE);
            StatusCode::InvalidHandle
        }
    })
}
