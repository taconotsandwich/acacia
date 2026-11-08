use acacia_ffi_abi::ArgError;
use alloc::string::String;
use core::cell::RefCell;

use crate::StatusCode;

#[cfg(feature = "std")]
thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

#[cfg(feature = "std")]
fn with_last_error<R>(f: impl FnOnce(&RefCell<String>) -> R) -> R {
    LAST_ERROR.with(f)
}

#[cfg(not(feature = "std"))]
/// With std off the buffer is process-global, not per thread, because the
/// no_std engine runs in one execution context.
static LAST_ERROR: acacia_core::__private::sync::Mutex<RefCell<String>> =
    acacia_core::__private::sync::Mutex::new(RefCell::new(String::new()));

#[cfg(not(feature = "std"))]
fn with_last_error<R>(f: impl FnOnce(&RefCell<String>) -> R) -> R {
    let guard = LAST_ERROR.lock();
    f(&guard)
}

/// Set the thread-local error message. Called by FFI functions before returning
/// a non-Ok status code.
pub fn set_last_error(msg: &str) {
    with_last_error(|e| {
        let mut buf = e.borrow_mut();
        buf.clear();
        buf.push_str(msg);
    });
}

/// Record a rejected FFI argument as the last error, `"<arg>: <reason>"`, and
/// return its status, [`StatusCode::InvalidArgument`].
pub fn report(arg: &'static str, err: ArgError) -> StatusCode {
    set_last_error(&alloc::format!("{arg}: {err}"));
    err.into()
}

/// Read the current thread-local error message as a clone, leaving the buffer intact.
/// Returns an empty string if none has been set. For in-process Rust callers that want to
/// log the detail a failed FFI call recorded with [`set_last_error`] (the FFI string
/// accessor [`acacia_get_last_error`] is awkward to call from within the runtime).
pub fn peek_last_error() -> String {
    with_last_error(|e| e.borrow().clone())
}

/// Copy the last error message into the caller-provided buffer as UTF-8 with a
/// null terminator.
///
/// Returns the number of bytes written (including the null terminator), or if
/// `buf` is null or `buf_len` is too small, returns the required buffer size
/// (including the null terminator) without writing anything.
///
/// If no error has been set, writes a single null byte and returns 1.
///
/// # Safety
///
/// `buf` must point to a writable buffer of at least `buf_len` bytes, or be
/// null (in which case only the required size is returned).
#[cfg(feature = "managed")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_get_last_error(buf: *mut u8, buf_len: i32) -> i32 {
    with_last_error(|e| {
        let error = e.borrow();
        let required = error.len() as i32 + 1; // +1 for null terminator

        if buf.is_null() || buf_len < required {
            return required;
        }

        unsafe {
            core::ptr::copy_nonoverlapping(error.as_ptr(), buf, error.len());
            *buf.add(error.len()) = 0; // null terminator
        }

        required
    })
}

/// Clear the thread-local error message.
#[cfg(feature = "managed")]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_clear_error() {
    with_last_error(|e| {
        e.borrow_mut().clear();
    });
}

#[cfg(all(test, feature = "managed"))]
#[path = "tests/error_buffer/mod.rs"]
mod tests;
