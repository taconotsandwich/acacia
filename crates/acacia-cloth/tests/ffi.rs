//! FFI-surface tests for the cloth component.
//!
//! The entry points validate before they reach for the world pointer, so the
//! rejection cases run without one installed and prove exactly that: an
//! out-of-range or non-finite argument is refused ahead of any component
//! lookup. One further test holds the domain FFI contract: the export table
//! names every `#[no_mangle]` item this crate declares.

use std::path::Path;

use acacia_cloth::ffi::{
    acacia_cloth_add_capsule_collider, acacia_cloth_add_sphere_collider,
    acacia_cloth_set_bend_stiffness, acacia_cloth_set_coefficients, acacia_cloth_set_damping,
    acacia_cloth_set_external_acceleration, acacia_cloth_set_friction,
    acacia_cloth_set_self_collision_distance, acacia_cloth_set_solver_frequency,
    acacia_cloth_set_stretch_stiffness, acacia_cloth_set_world_collision_distance,
    DOMAIN_FFI_EXPORTS,
};
use acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports;
use acacia_scripting_core::{FfiEntity, StatusCode};

#[test]
fn cloth_ffi_rejects_invalid_values_before_world_access() {
    let entity = FfiEntity(1);

    assert_eq!(
        unsafe { acacia_cloth_set_stretch_stiffness(entity, f32::NAN) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_bend_stiffness(entity, -0.01) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_damping(entity, 1.01) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_external_acceleration(entity, 0.0, f32::INFINITY, 0.0) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_friction(entity, f32::NEG_INFINITY) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_self_collision_distance(entity, f32::NAN) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_world_collision_distance(entity, -0.01) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_solver_frequency(entity, 0) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_set_coefficients(entity, std::ptr::null(), 1) },
        StatusCode::InvalidArgument
    );

    let invalid_coefficients = [0.0, f32::NAN];
    assert_eq!(
        unsafe { acacia_cloth_set_coefficients(entity, invalid_coefficients.as_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_cloth_add_capsule_collider(entity, 0.0, 0.0, 0.0, f32::NAN, 0.0, 0.0, 1.0)
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_cloth_add_sphere_collider(entity, 0.0, 0.0, 0.0, 0.0) },
        StatusCode::InvalidArgument
    );
}

/// The domain FFI contract: the export table is complete by construction, so
/// adding a `#[no_mangle]` item without registering it fails here rather than
/// silently leaving the symbol outside the domain's retention story.
#[test]
fn domain_table_registers_every_no_mangle_export() {
    let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let unregistered = unregistered_domain_ffi_exports(&source_root, &DOMAIN_FFI_EXPORTS)
        .expect("the acacia-cloth sources are readable");
    assert!(
        unregistered.is_empty(),
        "unregistered cloth FFI exports: {unregistered:?}"
    );
    assert_eq!(DOMAIN_FFI_EXPORTS.domain(), "cloth");
}
