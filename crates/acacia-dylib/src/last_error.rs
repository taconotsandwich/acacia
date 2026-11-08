use alloc::{ffi::CString, string::String};
#[cfg(feature = "std")]
use core::cell::RefCell;

#[cfg(feature = "std")]
std::thread_local! {
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

#[cfg(not(feature = "std"))]
static LAST_ERROR: spin::Mutex<Option<CString>> = spin::Mutex::new(None);

/// Store a per-thread error message that a C# caller can read after a failed
/// plugin call. Interior NUL bytes are stripped (CString cannot hold them).
/// With `std` disabled, the message is process-global rather than per-thread.
pub fn set_last_error(msg: impl Into<String>) {
    set_last_error_impl(msg.into());
}

#[cfg(feature = "std")]
fn set_last_error_impl(mut s: String) {
    s.retain(|c| c != '\0');
    let c = CString::new(s).unwrap_or_default();
    LAST_ERROR.with(|cell| *cell.borrow_mut() = Some(c));
}

#[cfg(not(feature = "std"))]
fn set_last_error_impl(mut s: String) {
    s.retain(|c| c != '\0');
    let c = CString::new(s).unwrap_or_default();
    *LAST_ERROR.lock() = Some(c);
}

/// Return a pointer to the NUL-terminated UTF-8 error string for the current
/// thread, or a pointer to an empty string if none has been set. With `std`, it
/// is valid until the next `set_last_error` call on the same thread. With `std`
/// disabled, the message is process-global and valid until any caller next
/// invokes `set_last_error`.
pub fn get_last_error() -> *const u8 {
    get_last_error_impl()
}

#[cfg(feature = "std")]
fn get_last_error_impl() -> *const u8 {
    LAST_ERROR.with(|cell| {
        let b = cell.borrow();
        match b.as_ref() {
            Some(c) => c.as_ptr().cast(),
            None => c"".as_ptr().cast(),
        }
    })
}

#[cfg(not(feature = "std"))]
fn get_last_error_impl() -> *const u8 {
    let guard = LAST_ERROR.lock();
    match guard.as_ref() {
        Some(c) => c.as_ptr().cast(),
        None => c"".as_ptr().cast(),
    }
}

// The tests read the returned pointer after other code may run; only the
// thread-local `std` slot keeps it alive across parallel tests.
#[cfg(all(test, feature = "std"))]
#[path = "tests/last_error/mod.rs"]
mod tests;
