//! Thin C ABI facade crate for `acacia-editor`.
//!
//! The wrapper re-exports the editor parent crate so managed hosts can load
//! `libacacia_editor` from a stable filename, and registers the linked package
//! editors when creating a host instance.

pub use acacia_editor::*;

/// Create an editor host handle with the registry populated from the package
/// editors linked into this cdylib.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_editor_host_create() -> *mut host::AcaciaEditorHostHandle {
    host::create_editor_host(|_registry: &mut acacia_editor_protocol::EditorRegistry| {
        #[cfg(feature = "editor-package-acacia-terrain2d")]
        acacia_terrain_editor::register(_registry);
        #[cfg(feature = "editor-package-acacia-tilemap3d")]
        acacia_tilemap_editor::register(_registry);
    })
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
