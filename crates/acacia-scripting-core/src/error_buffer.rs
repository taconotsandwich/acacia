use acacia_ffi_abi::ArgError;
#[cfg(feature = "managed")]
use acacia_ffi_abi::{copy_exact, query_out_slice};
use alloc::string::String;
#[cfg(not(feature = "std"))]
use core::cell::RefCell;

use crate::StatusCode;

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
    #[cfg(feature = "std")]
    acacia_ffi_abi::last_error::set(msg);
    #[cfg(not(feature = "std"))]
    with_last_error(|e| {
        let mut buf = e.borrow_mut();
        buf.clear();
        buf.push_str(msg);
    });
}

/// Record `message` as the last error, and that it is the typed error `code` of
/// the error type numbered `kind`, which C# throws the exception of. Both are
/// `RefusalKind` and the error's enum value in C#.
#[cfg(feature = "std")]
pub fn set_refusal(kind: u8, code: u8, message: &str) {
    acacia_ffi_abi::last_error::set_refusal(u32::from(kind) << 8 | u32::from(code), message);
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
/// accessor [`acacia_error_get_last`] is awkward to call from within the runtime).
pub fn peek_last_error() -> String {
    #[cfg(feature = "std")]
    {
        acacia_ffi_abi::last_error::peek()
    }
    #[cfg(not(feature = "std"))]
    {
        with_last_error(|e| e.borrow().clone())
    }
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
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_error_get_last(buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `buf` as `buf_len` writable bytes, or null to query the size.
        // A rejected pair writes nothing and is not reported: reporting it would
        // replace the message being read.
        let out = unsafe { query_out_slice(buf, buf_len) }.unwrap_or_default();
        acacia_ffi_abi::last_error::with(|error| {
            let required = error.len() + 1; // +1 for null terminator
            if out.len() >= required {
                let copied = copy_exact(out, error.as_bytes());
                out[copied.written].write(0);
            }
            required as i32
        })
    })
}

/// Take the typed refusal the last error was recorded with by [`set_refusal`]:
/// the error type's number times 256, plus the error's value. The largest `u32`
/// when the last error is no typed refusal. The message stays.
#[cfg(feature = "managed")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_error_take_refusal() -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_ffi_abi::last_error::NO_REFUSAL,
        acacia_ffi_abi::last_error::take_refusal,
    )
}

/// Clear the thread-local error message.
#[cfg(feature = "managed")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_error_clear() {
    acacia_ffi_abi::guard(|| {
        acacia_ffi_abi::last_error::clear();
    })
}

#[cfg(all(test, feature = "managed"))]
#[path = "tests/error_buffer/mod.rs"]
mod tests;
