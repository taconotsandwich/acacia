use std::cell::RefCell;
use std::ffi::CString;

thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Store a per-thread error message that a C# caller can read after a failed
/// plugin call. Interior NUL bytes are stripped (CString cannot hold them).
pub fn set_last_error(msg: impl Into<String>) {
    let mut s = msg.into();
    s.retain(|c| c != '\0');
    let c = CString::new(s).unwrap_or_default();
    LAST_ERROR.with(|cell| *cell.borrow_mut() = Some(c));
}

/// Return a pointer to the NUL-terminated UTF-8 error string for the current
/// thread, or a pointer to an empty string if none has been set. Valid until
/// the next `set_last_error` call on the same thread.
pub fn get_last_error() -> *const u8 {
    LAST_ERROR.with(|cell| {
        let b = cell.borrow();
        match b.as_ref() {
            Some(c) => c.as_ptr() as *const u8,
            None => c"".as_ptr().cast(),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    #[test]
    fn set_then_get_roundtrips() {
        set_last_error("hello");
        let ptr = get_last_error();
        let msg = unsafe { CStr::from_ptr(ptr as *const std::ffi::c_char) };
        assert_eq!(msg.to_str().unwrap(), "hello");
    }

    #[test]
    fn unset_yields_empty_string() {
        // Runs on its own fresh thread so the thread-local starts unset,
        // independent of other tests in this module.
        let result = std::thread::spawn(|| {
            let ptr = get_last_error();
            let msg = unsafe { CStr::from_ptr(ptr as *const std::ffi::c_char) };
            msg.to_str().unwrap().to_owned()
        })
        .join()
        .unwrap();
        assert_eq!(result, "");
    }

    #[test]
    fn interior_nul_is_stripped() {
        set_last_error("a\0b");
        let ptr = get_last_error();
        let msg = unsafe { CStr::from_ptr(ptr as *const std::ffi::c_char) };
        assert_eq!(msg.to_str().unwrap(), "ab");
    }
}
