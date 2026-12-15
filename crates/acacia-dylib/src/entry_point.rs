#[cfg(feature = "std")]
use alloc::format;
use alloc::string::ToString;
use core::convert::Infallible;
use core::fmt::Display;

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
pub fn guard_entry_point<R>(entry_point: &str, call: impl FnOnce() -> R) -> Result<R, EntryPointFault> {
    let mut panicked = false;
    let outcome = acacia_ffi_abi::guard_or(
        || {
            panicked = true;
            None
        },
        || Some(call()),
    );
    match outcome {
        Some(value) if !panicked => Ok(value),
        _ => {
            let detail = acacia_ffi_abi::last_error::peek();
            let detail = detail.strip_prefix("FFI panic: ").unwrap_or(&detail);
            crate::set_last_error(format!("entry point `{entry_point}` panicked: {detail}"));
            Err(EntryPointFault)
        }
    }
}

/// The no-std embedded path has no unwinding runtime and cannot load a dylib.
#[cfg(not(feature = "std"))]
pub fn guard_entry_point<R>(_entry_point: &str, call: impl FnOnce() -> R) -> Result<R, EntryPointFault> {
    Ok(call())
}

/// Run a Rust plugin's `load` on behalf of [`export_plugin!`](crate::export_plugin),
/// handing a failure or panic to the host as its error message.
///
/// # Safety
/// `host` must point to the host table the engine passed to `load`.
#[doc(hidden)]
pub unsafe fn run_plugin_load<E: Display>(
    host: *const PluginHost,
    load: impl FnOnce(&PluginHost) -> Result<(), E>,
) -> i32 {
    // SAFETY: this function's `# Safety` section requires `host` to point to the
    // engine's host table, which outlives the call to `load`.
    let host = unsafe { &*host };
    crate::last_error::connect_host(host.set_error);
    crate::profiler::connect_host(host);
    match guard_entry_point("load", || load(host)) {
        Ok(Ok(())) => PLUGIN_OK,
        Ok(Err(error)) => {
            crate::set_last_error(error.to_string());
            PLUGIN_LOAD_FAILED
        }
        // The guard already reported the panic.
        Err(EntryPointFault) => PLUGIN_LOAD_FAILED,
    }
}

/// The `load` of a Rust plugin that declares none. It still runs, because
/// connecting to the host is what lets `set_last_error` reach C#.
#[doc(hidden)]
pub fn no_plugin_load(_host: &PluginHost) -> Result<(), Infallible> {
    Ok(())
}

/// Run a Rust plugin's `unload` on behalf of [`export_plugin!`](crate::export_plugin).
/// A panic stops here: the engine is already done with the plugin.
#[doc(hidden)]
pub fn run_plugin_unload(unload: impl FnOnce()) {
    let _ = guard_entry_point("unload", unload);
}
