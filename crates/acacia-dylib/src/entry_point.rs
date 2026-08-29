#[cfg(feature = "std")]
use alloc::{format, string::String};
#[cfg(feature = "std")]
use core::{any::Any, panic::AssertUnwindSafe};
#[cfg(feature = "std")]
use std::panic::catch_unwind;

/// A panic caught before it could leave a plugin entry point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EntryPointFault;

/// Run one plugin entry point without allowing a Rust panic to cross the dylib.
///
/// The plugin-side copy must call this guard. Catching only in the host is too
/// late: the panic has already crossed into a separately linked Rust runtime.
/// The entry-point name and panic payload are retained in the plugin's last-error
/// slot for a host diagnostic.
#[cfg(feature = "std")]
pub fn guard_entry_point<R>(
    entry_point: &str,
    call: impl FnOnce() -> R,
) -> Result<R, EntryPointFault> {
    catch_unwind(AssertUnwindSafe(call)).map_err(|payload| {
        crate::set_last_error(format!(
            "entry point `{entry_point}` panicked: {}",
            panic_message(&*payload)
        ));
        EntryPointFault
    })
}

/// The no-std embedded path has no unwinding runtime and cannot load a dylib.
#[cfg(not(feature = "std"))]
pub fn guard_entry_point<R>(
    _entry_point: &str,
    call: impl FnOnce() -> R,
) -> Result<R, EntryPointFault> {
    Ok(call())
}

#[cfg(feature = "std")]
fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).into()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "non-string panic payload".into()
    }
}
