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
#[path = "tests/last_error/mod.rs"]
mod tests;
