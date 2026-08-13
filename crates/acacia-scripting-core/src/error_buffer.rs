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

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "managed")]
    fn read_error() -> String {
        let mut buf = vec![0u8; 256];
        let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), buf.len() as i32) };
        assert!(len > 0);
        let s = std::str::from_utf8(&buf[..len as usize - 1]).unwrap();
        s.to_owned()
    }

    #[cfg(feature = "managed")]
    #[test]
    fn set_and_read_error() {
        set_last_error("something broke");
        assert_eq!(read_error(), "something broke");
    }

    #[cfg(feature = "managed")]
    #[test]
    fn clear_error() {
        set_last_error("error");
        acacia_clear_error();
        assert_eq!(read_error(), "");
    }

    #[cfg(feature = "managed")]
    #[test]
    fn empty_error_returns_one() {
        acacia_clear_error();
        let mut buf = [0u8; 16];
        let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 1);
        assert_eq!(buf[0], 0);
    }

    #[cfg(feature = "managed")]
    #[test]
    fn null_buffer_returns_required_size() {
        set_last_error("hello");
        let len = unsafe { acacia_get_last_error(std::ptr::null_mut(), 0) };
        assert_eq!(len, 6);
    }

    #[cfg(feature = "managed")]
    #[test]
    fn buffer_too_small_returns_required_size() {
        set_last_error("hello world");
        let mut buf = [0u8; 4];
        let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), buf.len() as i32) };
        assert_eq!(len, 12);
    }

    #[cfg(feature = "managed")]
    #[test]
    fn overwrite_previous_error() {
        set_last_error("first");
        set_last_error("second");
        assert_eq!(read_error(), "second");
    }

    #[test]
    fn peek_returns_message_without_clearing() {
        set_last_error("detail");
        assert_eq!(peek_last_error(), "detail");
        // Peeking does not clear, so a subsequent read still sees it.
        assert_eq!(peek_last_error(), "detail");
    }

    #[test]
    fn peek_empty_returns_empty_string() {
        set_last_error("");
        assert_eq!(peek_last_error(), "");
    }
}
