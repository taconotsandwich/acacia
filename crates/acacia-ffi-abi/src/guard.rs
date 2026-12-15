//! Shared panic boundary for `extern "C"` exports.
//!
//! A Rust panic must never unwind across an `extern "C"` boundary. Every C ABI
//! export runs its body through [`guard`] (or [`guard_or`] when a primitive
//! return type carries a domain-specific failure status). If the body panics,
//! the guard catches the unwind, formats the panic payload into the shared
//! thread-local [`crate::last_error`] buffer, and returns the failure value.

/// Failure value returned by [`guard`] when a panic is caught at an
/// `extern "C"` boundary.
pub trait ExportReturn {
    /// Failure value returned after the panic has been recorded in the shared
    /// last-error buffer.
    fn panic_value() -> Self;
}

impl ExportReturn for () {
    fn panic_value() -> Self {}
}

impl ExportReturn for bool {
    fn panic_value() -> Self {
        false
    }
}

impl ExportReturn for i32 {
    fn panic_value() -> Self {
        -1
    }
}

impl ExportReturn for u8 {
    fn panic_value() -> Self {
        0
    }
}

impl ExportReturn for u16 {
    fn panic_value() -> Self {
        0
    }
}

impl ExportReturn for u32 {
    fn panic_value() -> Self {
        0
    }
}

impl ExportReturn for u64 {
    fn panic_value() -> Self {
        0
    }
}

impl ExportReturn for usize {
    fn panic_value() -> Self {
        0
    }
}

impl ExportReturn for f32 {
    fn panic_value() -> Self {
        0.0
    }
}

impl ExportReturn for f64 {
    fn panic_value() -> Self {
        0.0
    }
}

impl<T> ExportReturn for *const T {
    fn panic_value() -> Self {
        core::ptr::null()
    }
}

impl<T> ExportReturn for *mut T {
    fn panic_value() -> Self {
        core::ptr::null_mut()
    }
}

/// Runs `body` inside the shared `extern "C"` panic boundary.
///
/// If `body` panics, the panic payload is formatted and stored in the shared
/// thread-local last-error buffer and `on_panic()` produces the return value.
///
/// In `no_std` builds (where unwinding is unavailable), runs `body` directly.
pub fn guard_or<R>(on_panic: impl FnOnce() -> R, body: impl FnOnce() -> R) -> R {
    #[cfg(feature = "std")]
    {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
            Ok(value) => value,
            Err(payload) => {
                crate::last_error::set(&panic_message(&*payload));
                on_panic()
            }
        }
    }
    #[cfg(not(feature = "std"))]
    {
        let _ = on_panic;
        body()
    }
}

/// Runs `body` inside the shared `extern "C"` panic boundary, returning
/// [`ExportReturn::panic_value`] if `body` panics after recording the panic
/// message in the shared thread-local last-error buffer.
pub fn guard<R: ExportReturn>(body: impl FnOnce() -> R) -> R {
    guard_or(R::panic_value, body)
}

#[cfg(feature = "std")]
fn panic_message(payload: &(dyn core::any::Any + Send)) -> alloc::string::String {
    if let Some(msg) = payload.downcast_ref::<&str>() {
        alloc::format!("FFI panic: {msg}")
    } else if let Some(msg) = payload.downcast_ref::<alloc::string::String>() {
        alloc::format!("FFI panic: {msg}")
    } else {
        alloc::string::String::from("FFI panic: non-string panic payload")
    }
}

#[cfg(test)]
#[path = "tests/guard.rs"]
mod tests;
