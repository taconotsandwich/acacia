use alloc::string::String;

/// ABI version tag. Plugins must be compiled against the same version.
pub const ABI_V1: u64 = 1;

/// C-ABI manifest returned by `_acacia_manifest()`.
///
/// All pointers reference static data baked into the plugin binary --
/// no allocation, no lifetime concerns.
#[repr(C)]
pub struct LibManifest {
    /// Null-terminated UTF-8 library name.
    pub name: *const u8,
    /// Null-terminated UTF-8 semantic version string.
    pub version: *const u8,
    /// ABI version tag. Must match engine's `ABI_V1`.
    pub abi_version: u64,
    /// Pointer to array of `ExportEntry`.
    pub exports: *const ExportEntry,
    /// Number of entries in the exports array.
    pub export_count: usize,
}

// Safety: LibManifest contains only raw pointers to static data and plain integers.
// The pointers are never dereferenced across threads -- they point to immutable
// static byte arrays baked into the plugin binary.
unsafe impl Send for LibManifest {}
unsafe impl Sync for LibManifest {}

/// A single exported function declaration.
#[repr(C)]
pub struct ExportEntry {
    /// Null-terminated UTF-8 function name matching the actual symbol.
    pub name: *const u8,
}

unsafe impl Send for ExportEntry {}
unsafe impl Sync for ExportEntry {}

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
