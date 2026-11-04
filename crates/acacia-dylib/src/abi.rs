use alloc::string::String;
use core::ffi::{c_char, c_void};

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
