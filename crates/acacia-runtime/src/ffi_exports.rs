#[cfg(feature = "scripting")]
pub(super) fn retain_ffi_symbol(symbol: usize) {
    std::hint::black_box(symbol);
}

/// Retain the native FFI surface in host binaries that initialize managed
/// Acacia scripts in-process.
#[cfg(feature = "scripting")]
pub fn retain_managed_pinvoke_exports() {
    // Sentinel probed by the managed NativeLibraryResolver to confirm the
    // current process image carries the live FFI surface. Must stay in the
    // dynamic symbol table; see crates/acacia-scripting-core/src/host_marker.rs.
    #[cfg(not(target_arch = "wasm32"))]
    retain_ffi_symbol(acacia_script_cs::acacia_ffi_main_program_marker as *const () as usize);
    retain_ffi_symbol(crate::package_ffi::register as *const () as usize);
    #[cfg(feature = "test-fixtures")]
    retain_ffi_symbol(crate::package_ffi::acacia_test_package_ffi_register as *const () as usize);
    #[cfg(feature = "test-fixtures")]
    {
        retain_ffi_symbol(crate::test_world::acacia_test_world_install as *const () as usize);
        retain_ffi_symbol(crate::test_world::acacia_test_world_register_component as *const () as usize);
        retain_ffi_symbol(crate::test_world::acacia_test_world_uninstall as *const () as usize);
        retain_ffi_symbol(crate::test_world::acacia_test_world_load_float_curve as *const () as usize);
    }
    #[cfg(all(feature = "test-fixtures", feature = "acacia-rendering"))]
    {
        retain_ffi_symbol(crate::test_world::acacia_test_world_assemble_renderers as *const () as usize);
        retain_ffi_symbol(crate::test_world::acacia_test_world_drain_dropped_handles as *const () as usize);
    }
    #[cfg(all(feature = "test-fixtures", feature = "acacia-compute"))]
    {
        retain_ffi_symbol(
            crate::test_world::compute_readback::acacia_test_compute_readback_world_install as *const () as usize,
        );
        retain_ffi_symbol(
            crate::test_world::compute_readback::acacia_test_compute_readback_world_uninstall as *const () as usize,
        );
        retain_ffi_symbol(crate::test_world::compute_readback::acacia_test_compute_readback_step as *const () as usize);
        retain_ffi_symbol(
            crate::test_world::compute_readback::acacia_test_compute_readback_fill_texture as *const () as usize,
        );
    }
    #[cfg(all(feature = "test-fixtures", any(feature = "dimension-2d", feature = "dimension-3d")))]
    retain_ffi_symbol(crate::test_world::acacia_test_world_load_zone_profile as *const () as usize);

    // The bulk of the FFI surface is described by the acacia-bindgen API
    // descriptors; retention for it is generated into
    // bindings/output/ffi_retain.rs. Symbol-name based, so it can never drift
    // from the engine's Rust module tree the way this hand-list used to.
    super::retain_generated_ffi_exports();

    // Read by C#'s `PluginError` and `NativePluginSignatures`, which look them up
    // by name.
    #[cfg(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
    {
        retain_ffi_symbol(acacia_dylib::acacia_plugin_last_error as *const () as usize);
        retain_ffi_symbol(acacia_dylib::acacia_plugin_check_export as *const () as usize);
    }
}
