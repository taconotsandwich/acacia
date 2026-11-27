use std::path::Path;

use acacia_physics3d_ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::{FfiVec3, StatusCode};

// Six descriptor domains share this target, so the cases stay in a module each
// rather than being `include!`d into one namespace: several halves declare
// their own `setup_world` and `reset_dispatch_state`.
mod character;
mod collider;
mod conversions;
mod joints;
mod live_rigidbody;
mod physics_debug;
mod physics_query;
mod plugin_joint;
mod rigidbody;

/// Calls an export with one output slot that starts at `value` and returns
/// what the slot holds on `Ok`.
fn written<T: Copy>(
    mut value: T,
    call: impl FnOnce(Out<'_, T>) -> StatusCode,
) -> Result<T, StatusCode> {
    match call(Out::from(&mut value)) {
        StatusCode::Ok => Ok(value),
        status => Err(status),
    }
}

/// The vector a read-back slot starts from: no case reads back zero.
const ZERO: FfiVec3 = FfiVec3 {
    x: 0.0,
    y: 0.0,
    z: 0.0,
};

#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-physics3d-ffi sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered physics3d FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "physics3d");
}
