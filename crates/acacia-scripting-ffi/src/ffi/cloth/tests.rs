use acacia_scripting_core::{FfiEntity, StatusCode};

use super::*;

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
