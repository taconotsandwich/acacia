//! FFI-surface tests for the navigation domain.
//!
//! Each module here names the source module it covers. One further test holds
//! the domain FFI contract: the export table names every `#[no_mangle]` item
//! this crate declares, so an entry point added without a table row fails
//! here rather than silently falling out of the program image at link time.

use std::path::Path;

use acacia_navigation_core::ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

#[path = "ffi/handle.rs"]
mod handle;
#[path = "ffi/streaming.rs"]
mod streaming;
#[path = "ffi/test_fixtures.rs"]
mod test_fixtures;
#[path = "ffi/world.rs"]
mod world;

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-navigation-core sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered navigation FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "navigation");
}
