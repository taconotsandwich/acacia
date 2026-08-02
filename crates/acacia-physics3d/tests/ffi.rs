use std::path::Path;

use acacia_physics3d::ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

// Six descriptor domains share this target, so the cases stay in a module each
// rather than being `include!`d into one namespace: several halves declare
// their own `setup_world` and `reset_dispatch_state`.
#[path = "ffi/character.rs"]
mod character;
#[path = "ffi/collider.rs"]
mod collider;
#[path = "ffi/conversions.rs"]
mod conversions;
#[path = "ffi/joints.rs"]
mod joints;
#[path = "ffi/physics_debug.rs"]
mod physics_debug;
#[path = "ffi/physics_query.rs"]
mod physics_query;
#[path = "ffi/rigidbody.rs"]
mod rigidbody;

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-physics3d sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered physics3d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "physics3d");
}
