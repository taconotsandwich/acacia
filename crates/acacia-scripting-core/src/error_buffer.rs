use std::cell::RefCell;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Set the thread-local error message. Called by FFI functions before returning
/// a non-Ok status code.
pub fn set_last_error(msg: &str) {
    LAST_ERROR.with(|e| {
        let mut buf = e.borrow_mut();
        buf.clear();
        buf.push_str(msg);
    });
}

/// Read the current thread-local error message as a clone, leaving the buffer intact.
/// Returns an empty string if none has been set. For in-process Rust callers that want to
/// log the detail a failed FFI call recorded with [`set_last_error`] (the FFI string
/// accessor [`acacia_get_last_error`] is awkward to call from within the runtime).
pub fn peek_last_error() -> String {
    LAST_ERROR.with(|e| e.borrow().clone())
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
#[no_mangle]
pub unsafe extern "C" fn acacia_get_last_error(buf: *mut u8, buf_len: i32) -> i32 {
    LAST_ERROR.with(|e| {
        let error = e.borrow();
        let required = error.len() as i32 + 1; // +1 for null terminator

        if buf.is_null() || buf_len < required {
            return required;
        }

        unsafe {
            std::ptr::copy_nonoverlapping(error.as_ptr(), buf, error.len());
            *buf.add(error.len()) = 0; // null terminator
        }

        required
    })
}

/// Clear the thread-local error message.
#[cfg(feature = "managed")]
#[no_mangle]
pub extern "C" fn acacia_clear_error() {
    LAST_ERROR.with(|e| {
        e.borrow_mut().clear();
    });
}

#[cfg(all(test, feature = "managed"))]
#[path = "tests/error_buffer/mod.rs"]
mod tests;
