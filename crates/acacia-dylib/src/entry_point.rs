#[cfg(feature = "std")]
use alloc::format;
use alloc::{ffi::CString, string::String};
use core::ffi::CStr;
#[cfg(feature = "std")]
use core::{any::Any, panic::AssertUnwindSafe};
#[cfg(feature = "std")]
use std::panic::catch_unwind;

use crate::abi::{PLUGIN_LOAD_FAILED, PLUGIN_OK, PluginHost};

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

/// Run a Rust plugin's `load` on behalf of [`export_plugin!`](crate::export_plugin),
/// handing a failure or panic to the host as its error message.
///
/// # Safety
/// `host` must point to the host table the engine passed to `load`.
#[doc(hidden)]
pub unsafe fn run_plugin_load(
    host: *const PluginHost,
    load: impl FnOnce(&PluginHost) -> Result<(), String>,
) -> i32 {
    // SAFETY: this function's `# Safety` section requires `host` to point to the
    // engine's host table, which outlives the call to `load`.
    let host = unsafe { &*host };
    let message = match guard_entry_point("load", || load(host)) {
        Ok(Ok(())) => return PLUGIN_OK,
        Ok(Err(message)) => message,
        // SAFETY: `get_last_error` returns this thread's NUL-terminated message,
        // which the guard just set and nothing replaces before this copy.
        Err(EntryPointFault) => unsafe { CStr::from_ptr(crate::get_last_error().cast()) }
            .to_string_lossy()
            .into_owned(),
    };
    let message = CString::new(message.replace('\0', "")).unwrap_or_default();
    // SAFETY: `set_error` is the host's own function, and `message` is a
    // NUL-terminated string it copies before returning.
    unsafe { (host.set_error)(message.as_ptr()) };
    PLUGIN_LOAD_FAILED
}

/// Run a Rust plugin's `unload` on behalf of [`export_plugin!`](crate::export_plugin).
/// A panic stops here: the engine is already done with the plugin.
#[doc(hidden)]
pub fn run_plugin_unload(unload: impl FnOnce()) {
    let _ = guard_entry_point("unload", unload);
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
