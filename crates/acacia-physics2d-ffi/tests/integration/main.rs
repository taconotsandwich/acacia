use std::path::Path;

use acacia_physics2d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{Out, out_value};
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

// Six descriptor domains share this target, so the cases stay in a module each
// rather than being `include!`d into one namespace: each declares its own
// `setup_world`.
mod gravity;
mod physics;
mod rigidbody;

/// Calls an export with one output slot and returns what it wrote on `Ok`.
fn written<T: Copy + Default>(
    call: impl FnOnce(Out<'_, T>) -> StatusCode,
) -> Result<T, StatusCode> {
    match out_value(call) {
        (StatusCode::Ok, value) => Ok(value),
        (status, _) => Err(status),
    }
}

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-physics2d-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered physics2d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "physics2d");
}
