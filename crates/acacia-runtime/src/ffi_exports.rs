#[cfg(feature = "scripting")]
#[path = "ffi_exports/supplemental.rs"]
mod supplemental;

#[cfg(feature = "scripting")]
pub(super) fn retain_ffi_symbol(symbol: usize) {
    std::hint::black_box(symbol);
}

/// Retain the native FFI surface in host binaries that initialize managed
/// Acacia scripts in-process. A no-op when the C# scripting host is stripped
/// (`scripting` off): there is no managed side to resolve these symbols, so the
/// linker is free to garbage-collect the unreferenced FFI exports.
pub fn retain_managed_pinvoke_exports() {
    #[cfg(feature = "scripting")]
    {
        // Sentinel probed by the managed NativeLibraryResolver to confirm the
        // current process image carries the live FFI surface. Must stay in the
        // dynamic symbol table; see crates/acacia-scripting-core/src/host_marker.rs.
        #[cfg(not(target_arch = "wasm32"))]
        retain_ffi_symbol(acacia_script_cs::acacia_ffi_main_program_marker as *const () as usize);

        // The bulk of the FFI surface is described by the acacia-bindgen API
        // descriptors; retention for it is generated into
        // bindings/output/ffi_retain.rs. Symbol-name based, so it can never drift
        // from the engine's Rust module tree the way this hand-list used to.
        super::retain_generated_ffi_exports();

        supplemental::retain_supplemental_ffi_exports();
    }
}
