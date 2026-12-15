//! Shared thread-local last-error message buffer for C ABI exports.
//!
//! Exports record diagnostic messages here before returning a failure status
//! (or when [`crate::guard`] catches a panic). The managed host reads and
//! clears this buffer through `acacia_error_get_last` and `acacia_error_clear`.

use std::cell::RefCell;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Replaces the current thread's last-error message with `msg`.
pub fn set(msg: &str) {
    LAST_ERROR.with(|cell| {
        if let Ok(mut buf) = cell.try_borrow_mut() {
            buf.clear();
            buf.push_str(msg);
        }
    });
}

/// Clears the current thread's last-error message.
pub fn clear() {
    LAST_ERROR.with(|cell| {
        if let Ok(mut buf) = cell.try_borrow_mut() {
            buf.clear();
        }
    });
}

/// Returns a clone of the current thread's last-error message without clearing
/// it, or an empty string if none is set.
#[must_use]
pub fn peek() -> String {
    LAST_ERROR.with(|cell| cell.borrow().clone())
}

/// Borrows the current thread's last-error message for reading.
pub fn with<R>(f: impl FnOnce(&str) -> R) -> R {
    LAST_ERROR.with(|cell| f(&cell.borrow()))
}
