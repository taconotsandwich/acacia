//! Thin C ABI library crate for `acacia-editor-ffi`.
//!
//! Links `acacia-editor-ffi`'s exports under the stable `acacia_editor` library
//! name and registers linked package editors when creating a host instance.

#[used]
static RETAIN_EDITOR_FFI_EXPORTS: fn() = acacia_editor_ffi::retain_exports;

/// Create an editor host handle with the registry populated from the package
/// editors linked into this cdylib. Returns `0` on failure.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_editor_host_create() -> u64 {
    acacia_ffi_abi::guard(|| {
        acacia_editor_ffi::create_editor_host(|_registry: &mut acacia_editor_protocol::EditorRegistry| {
            #[cfg(feature = "editor-package-acacia-terrain2d")]
            acacia_terrain2d_editor::register(_registry);
            #[cfg(feature = "editor-package-acacia-terrain3d")]
            acacia_terrain3d_editor::register(_registry);
            #[cfg(any(
                feature = "editor-package-acacia-tilemap",
                feature = "editor-package-acacia-tilemap3d"
            ))]
            acacia_tilemap_editor::register(_registry);
            #[cfg(feature = "editor-package-acacia-tilemap")]
            acacia_tilemap2d_editor::register(_registry);
            #[cfg(feature = "editor-package-acacia-tilemap3d")]
            acacia_tilemap3d_editor::register(_registry);
        })
    })
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
