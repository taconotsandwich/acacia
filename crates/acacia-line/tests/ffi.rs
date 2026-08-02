//! FFI-surface tests for the line and trail renderer components.
//!
//! Each test sets the thread-local World pointer, exercises the `extern "C"`
//! entry points exposed by `acacia_line::ffi`, and clears the pointer on the
//! way out so other tests start clean. One further test holds the domain FFI
//! contract: the export table names every `#[no_mangle]` item this crate
//! declares.

use std::path::Path;

use acacia_line::ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

// Two descriptor domains share this target, so the cases stay in a module
// each rather than being `include!`d into one namespace: both halves declare
// their own `setup_world` and `reset_dispatch_state`.
#[path = "ffi/line_renderer.rs"]
mod line_renderer;
#[path = "ffi/trail_renderer.rs"]
mod trail_renderer;

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[no_mangle]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-line sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered line FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "line");
}
