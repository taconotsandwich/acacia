//! The engine's side of a plugin's `load`: the host table, and the services it
//! offers.

use core::ffi::{CStr, c_char, c_void};
use std::sync::RwLock;

use crate::abi::{
    LOG_DEBUG, LOG_ERROR, LOG_SERVICE, LOG_TRACE, LOG_WARN, LogV1, PLUGIN_ABI, PluginHost,
};

struct Service {
    name: &'static CStr,
    version: u32,
    /// Shared by every plugin thread, so only `Sync` tables are offered.
    table: &'static dyn Sync,
}

static SERVICES: RwLock<Vec<Service>> = RwLock::new(Vec::new());

/// Offer a service to every plugin this process loads from now on. Registering
/// the same name and version again replaces the table.
pub fn register_service<T: Sync>(name: &'static CStr, version: u32, table: &'static T) {
    let mut services = SERVICES
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    services.retain(|service| service.name != name || service.version != version);
    services.push(Service {
        name,
        version,
        table,
    });
}

/// # Safety
/// `name` must be null or a valid NUL-terminated string.
unsafe extern "C" fn get_service(name: *const c_char, version: u32) -> *const c_void {
    if name.is_null() {
        return core::ptr::null();
    }
    // SAFETY: `name` is non-null, and this function's `# Safety` section requires
    // it to be NUL-terminated; it is only compared while borrowed here.
    let name = unsafe { CStr::from_ptr(name) };
    if name == LOG_SERVICE && version == 1 {
        return core::ptr::from_ref(&LOG).cast();
    }
    let services = SERVICES
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    services
        .iter()
        .find(|service| service.name == name && service.version == version)
        .map_or(core::ptr::null(), |service| {
            core::ptr::from_ref(service.table).cast()
        })
}

/// # Safety
/// `message` must be null or a valid NUL-terminated string.
unsafe extern "C" fn set_error(message: *const c_char) {
    if message.is_null() {
        crate::set_last_error("");
        return;
    }
    // SAFETY: `message` is non-null, and this function's `# Safety` section
    // requires it to be NUL-terminated; it is copied before this returns.
    let message = unsafe { CStr::from_ptr(message) };
    crate::set_last_error(message.to_string_lossy());
}

static LOG: LogV1 = LogV1 { write: log_write };

/// # Safety
/// `message` must be null or a valid NUL-terminated string.
unsafe extern "C" fn log_write(level: i32, message: *const c_char) {
    if message.is_null() {
        return;
    }
    // SAFETY: `message` is non-null, and this function's `# Safety` section
    // requires it to be NUL-terminated; it is only read before this returns.
    let message = unsafe { CStr::from_ptr(message) }.to_string_lossy();
    match level {
        LOG_ERROR => tracing::error!(target: "acacia_plugin", "{message}"),
        LOG_WARN => tracing::warn!(target: "acacia_plugin", "{message}"),
        LOG_DEBUG => tracing::debug!(target: "acacia_plugin", "{message}"),
        LOG_TRACE => tracing::trace!(target: "acacia_plugin", "{message}"),
        _ => tracing::info!(target: "acacia_plugin", "{message}"),
    }
}

pub(crate) static HOST: PluginHost = PluginHost {
    struct_size: size_of::<PluginHost>() as u32,
    abi_version: PLUGIN_ABI,
    get_service,
    set_error,
};
