//! Shared thread-local last-error message buffer for C ABI exports.
//!
//! Exports record diagnostic messages here before returning a failure status
//! (or when [`crate::guard`] catches a panic). The managed host reads and
//! clears this buffer through `acacia_error_get_last` and `acacia_error_clear`.
//! An export that refuses a call with a typed error keeps that error's number
//! beside the message, for `acacia_error_take_refusal`.

use std::cell::{Cell, RefCell};

/// What [`take_refusal`] answers when the last error is no typed refusal.
pub const NO_REFUSAL: u32 = u32::MAX;

thread_local! {
    static LAST_ERROR: RefCell<String> = const { RefCell::new(String::new()) };
    static REFUSAL: Cell<u32> = const { Cell::new(NO_REFUSAL) };
}

/// Replaces the current thread's last-error message with `msg`.
pub fn set(msg: &str) {
    REFUSAL.set(NO_REFUSAL);
    LAST_ERROR.with(|cell| {
        if let Ok(mut buf) = cell.try_borrow_mut() {
            buf.clear();
            buf.push_str(msg);
        }
    });
}

/// Replaces the last-error message with `msg` and keeps `refusal`, the number of
/// the typed error it describes, until the next error or [`take_refusal`].
pub fn set_refusal(refusal: u32, msg: &str) {
    set(msg);
    REFUSAL.set(refusal);
}

/// Takes the number the last error was kept with, or [`NO_REFUSAL`]. The
/// message stays.
pub fn take_refusal() -> u32 {
    REFUSAL.replace(NO_REFUSAL)
}

/// Clears the current thread's last-error message.
pub fn clear() {
    REFUSAL.set(NO_REFUSAL);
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
