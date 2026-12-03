//! The crate's one integration test binary: FFI-surface tests for the line and
//! trail renderer components.
//!
//! Each test binds a World only while it calls the `extern "C"` entry points
//! exposed by `acacia_rendering3d_ffi`, so other tests start clean. One further
//! test holds the domain FFI contract: the export table names every
//! `#[unsafe(no_mangle)]` item this crate declares.

use std::path::Path;

use acacia_rendering3d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

// Two descriptor domains share this target, so the cases stay in a module
// each rather than being `include!`d into one namespace: both halves declare
// their own `setup_world` and `reset_dispatch_state`.
mod line_renderer;
mod trail_renderer;

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[unsafe(no_mangle)]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-rendering3d-ffi sources are readable");
    unregistered.sort();
    let expected: &[&str] = if cfg!(feature = "test-fixtures") {
        &[]
    } else {
        &[
            "acacia_test_tween_material_change",
            "acacia_test_tween_material_install",
            "acacia_test_tween_material_override_present",
            "acacia_test_tween_material_property_key",
        ]
    };
    assert_eq!(unregistered, expected, "unregistered rendering3d FFI exports");
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "rendering3d");
}
