use std::mem::MaybeUninit;
use std::path::Path;

use acacia_physics3d::ffi::DOMAIN_FFI_EXPORTS;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;

// Six descriptor domains share this target, so the cases stay in a module each
// rather than being `include!`d into one namespace: several halves declare
// their own `setup_world` and `reset_dispatch_state`.
mod character;
mod collider;
mod conversions;
mod joints;
mod physics_debug;
mod physics_query;
mod rigidbody;

/// Calls an export with one output slot and returns what it wrote on `Ok`.
fn written<T>(call: impl FnOnce(Out<'_, T>) -> StatusCode) -> Result<T, StatusCode> {
    let mut slot = MaybeUninit::uninit();
    match call(Some(&mut slot)) {
        // SAFETY: the physics3d exports write their output before returning Ok.
        StatusCode::Ok => Ok(unsafe { slot.assume_init() }),
        status => Err(status),
    }
}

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
