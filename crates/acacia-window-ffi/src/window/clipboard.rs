//! A window's clipboard for C#: each exchange is the window's task behind a
//! handle, which C# polls, takes the result of and disposes.

use acacia_core::Task;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, SyncHandleTable, copy_exact, query_out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::{StatusCode, report};
use acacia_window::WindowError;
use acacia_window::engine::{read_window_clipboard_text, write_window_clipboard_text};

use super::{FFI_ERROR_BOOL, window_error_status};

const INVALID_HANDLE: &str = "invalid window clipboard operation handle";

/// One exchange behind a handle: the window's task until it ends, then its
/// result, kept until C# takes it. A read ends with its text and a write
/// with none.
struct ClipboardAsyncOp {
    task: Option<Task<String, WindowError>>,
    result: Option<Result<String, WindowError>>,
}

impl ClipboardAsyncOp {
    fn result(&mut self) -> Option<&Result<String, WindowError>> {
        if let Some(task) = self.task.take() {
            match task.try_take() {
                Ok(result) => self.result = Some(result),
                Err(task) => self.task = Some(task),
            }
        }
        self.result.as_ref()
    }
}

/// The exchanges C# holds a handle to. C# releases each: by taking its
/// result, or by disposing a handle it no longer waits on.
static CLIPBOARD_ASYNC_OPS: SyncHandleTable<ClipboardAsyncOp> = SyncHandleTable::new();

/// Begin an exchange in the bound world and keep its task behind a new
/// handle. One that cannot begin returns 0 with the last error set: the
/// window is unknown, or the world has no window backend to answer. An
/// exchange that finds every handle in use also returns 0 with the last error
/// set, and still runs.
fn start_clipboard_async_op(begin: impl FnOnce(&mut World) -> Result<Task<String, WindowError>, WindowError>) -> u64 {
    match write_world(begin) {
        Some(Ok(task)) => CLIPBOARD_ASYNC_OPS.insert_or_error(
            ClipboardAsyncOp {
                task: Some(task),
                result: None,
            },
            "every window clipboard operation handle is in use",
        ),
        Some(Err(error)) => {
            window_error_status(&error);
            0
        }
        None => {
            set_last_error("no world pointer set");
            0
        }
    }
}

/// Begin reading the window's clipboard as text. Returns the handle of the
/// exchange, or 0 with the last error set when it cannot begin.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_read_clipboard_text_async_by_id(window_id: u64) -> u64 {
    acacia_ffi_abi::guard(|| {
        start_clipboard_async_op(|world| {
            read_window_clipboard_text(world, acacia_core::engine::window_id_from_raw(window_id))
        })
    })
}

/// Begin putting UTF-8 text on the window's clipboard. Returns the handle of
/// the exchange, or 0 with the last error set when it cannot begin.
///
/// # Safety
///
/// `ptr` must point to `len` readable bytes unless `len` is zero.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_write_clipboard_text_async_by_id(
    window_id: u64,
    ptr: *const u8,
    len: i32,
) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `ptr` as `len` readable UTF-8 bytes.
        let text = match unsafe { utf8(ptr, len) } {
            Ok(value) => value.to_owned(),
            Err(err) => {
                report("ptr", err);
                return 0;
            }
        };
        start_clipboard_async_op(|world| {
            let written = write_window_clipboard_text(world, acacia_core::engine::window_id_from_raw(window_id), text)?;
            Ok(written.map(|()| Ok(String::new())))
        })
    })
}

/// Whether the exchange has ended: 1 once its result can be taken and 0
/// while the platform has not answered. A handle that names no exchange
/// returns 255 with the last error set, so nothing waits on it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_clipboard_async_is_complete(handle: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        CLIPBOARD_ASYNC_OPS
            .with_mut(handle, |op| u8::from(op.result().is_some()))
            .unwrap_or_else(|| {
                set_last_error(INVALID_HANDLE);
                FFI_ERROR_BOOL
            })
    })
}

/// Take the result of an exchange that has ended. A read's text is copied to
/// `out_buf` as UTF-8 and its byte length written to `out_written`; a write
/// has no text and writes 0. The handle is released once the text fits, so a
/// null or too small `out_buf` learns the length and keeps the handle for a
/// second call. An exchange that failed returns its status, sets the last
/// error and releases the handle. Taking one that is still pending is the
/// caller's mistake: it returns `InvalidArgument` and keeps the handle, so
/// `NotReady` always says the exchange failed.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_window_clipboard_async_take(
    handle: u64,
    out_buf: *mut u8,
    buf_len: u32,
    out_written: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to
        // query the length.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_buf", err),
        };
        if out_written.is_null() {
            return report("out_written", ArgError::Null { len: None });
        }

        enum TakeOutcome {
            /// The text was copied out, so the exchange is over.
            Taken(u32),
            /// The text needs a buffer of this many bytes.
            TooSmall(u32),
            Failed(StatusCode),
            Pending,
        }

        let outcome = CLIPBOARD_ASYNC_OPS.with_mut(handle, |op| match op.result() {
            None => TakeOutcome::Pending,
            Some(Err(error)) => TakeOutcome::Failed(window_error_status(error)),
            Some(Ok(text)) => {
                let required = u32::try_from(text.len()).unwrap_or(u32::MAX);
                if copy_exact(out, text.as_bytes()).is_complete() {
                    TakeOutcome::Taken(required)
                } else {
                    TakeOutcome::TooSmall(required)
                }
            }
        });

        match outcome {
            None => {
                set_last_error(INVALID_HANDLE);
                StatusCode::InvalidHandle
            }
            Some(TakeOutcome::Pending) => {
                set_last_error("window clipboard operation is still pending");
                StatusCode::InvalidArgument
            }
            Some(TakeOutcome::Failed(status)) => {
                let _ = CLIPBOARD_ASYNC_OPS.remove(handle);
                status
            }
            Some(TakeOutcome::TooSmall(required)) => {
                out_written.write(required);
                StatusCode::Ok
            }
            Some(TakeOutcome::Taken(written)) => {
                let _ = CLIPBOARD_ASYNC_OPS.remove(handle);
                out_written.write(written);
                StatusCode::Ok
            }
        }
    })
}

/// Release an exchange whose result C# will not take. The exchange itself
/// still runs: a write still reaches the platform.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_window_clipboard_async_dispose(handle: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if CLIPBOARD_ASYNC_OPS.remove(handle).is_some() {
            StatusCode::Ok
        } else {
            set_last_error(INVALID_HANDLE);
            StatusCode::InvalidHandle
        }
    })
}
