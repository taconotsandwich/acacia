use alloc::string::String;
use core::ffi::{CStr, c_char, c_void};

/// The ABI version a plugin declares. `include/acacia_plugin.h`, the contract
/// these layouts mirror, carries the same value as `ACACIA_PLUGIN_ABI`.
pub const PLUGIN_ABI: u32 = 2;

/// What a plugin's `load` returns on success. Any other value refuses the plugin.
pub const PLUGIN_OK: i32 = 0;

/// What a `load` written with [`export_plugin!`](crate::export_plugin) returns
/// when it fails or panics.
pub const PLUGIN_LOAD_FAILED: i32 = -1;

/// A plugin's entry symbol is this prefix followed by its library's name, so
/// several plugins can link into one executable.
pub const PLUGIN_ENTRY_PREFIX: &str = "acacia_plugin_entry_";

/// What the engine offers a plugin's `load`.
#[repr(C)]
pub struct PluginHost {
    pub struct_size: u32,
    pub abi_version: u32,
    /// The named service at this version, or null if this host has none.
    pub get_service: unsafe extern "C" fn(name: *const c_char, version: u32) -> *const c_void,
    /// Records the calling thread's error message, copied before this returns.
    pub set_error: unsafe extern "C" fn(message: *const c_char),
}

/// The logging service's name. Every host offers it at version 1.
pub const LOG_SERVICE: &CStr = c"acacia.log";

pub const LOG_ERROR: i32 = 0;
pub const LOG_WARN: i32 = 1;
pub const LOG_INFO: i32 = 2;
pub const LOG_DEBUG: i32 = 3;
pub const LOG_TRACE: i32 = 4;

/// The table behind [`LOG_SERVICE`]. An unknown level logs as info.
#[repr(C)]
pub struct LogV1 {
    pub write: unsafe extern "C" fn(level: i32, message: *const c_char),
}

/// The profiler service's name. Hosts that run a game offer it at version 1, if
/// the engine was built with its profiler.
pub const PROFILER_SERVICE: &CStr = c"acacia.profiler";

/// The table behind [`PROFILER_SERVICE`]. Scopes nest per thread, so a scope ends
/// on the thread that began it.
#[repr(C)]
pub struct ProfilerV1 {
    pub begin_scope: unsafe extern "C" fn(name: *const c_char),
    pub end_scope: unsafe extern "C" fn(),
}

/// A function a plugin exports by name.
#[repr(C)]
pub struct PluginExport {
    pub name: *const c_char,
    pub function: *const (),
    /// How to call it, such as `status(f32)`. May be null.
    pub signature: *const c_char,
}

/// A plugin's description of itself, returned by its entry symbol.
#[repr(C)]
pub struct PluginInfo {
    pub struct_size: u32,
    pub abi_version: u32,
    pub name: *const c_char,
    pub version: *const c_char,
    pub exports: *const PluginExport,
    pub export_count: usize,
    pub load: Option<unsafe extern "C" fn(host: *const PluginHost) -> i32>,
    pub unload: Option<unsafe extern "C" fn()>,
}

/// Safe Rust mirror of a loaded library's metadata.
#[derive(Debug, Clone)]
pub struct LibMeta {
    pub name: String,
    pub version: String,
}

/// A project config entry for a native plugin.
/// Maps to `[native_plugins.<name>]` in `acacia.toml`.
#[derive(Debug, Clone)]
pub struct NativePluginEntry {
    /// Path to the plugin crate directory, relative to the project root.
    pub path: String,
}

#[cfg(test)]
#[path = "tests/abi/mod.rs"]
mod tests;
