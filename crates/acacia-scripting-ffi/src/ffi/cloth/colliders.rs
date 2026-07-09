use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::{require_finite_vec3, require_positive, with_cloth_mut};

/// Add a capsule collider to the cloth.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_add_capsule_collider(
    entity: FfiEntity,
    start_x: f32,
    start_y: f32,
    start_z: f32,
    end_x: f32,
    end_y: f32,
    end_z: f32,
    radius: f32,
) -> StatusCode {
    if !require_finite_vec3("capsule start", start_x, start_y, start_z) {
        return StatusCode::InvalidArgument;
    }
    if !require_finite_vec3("capsule end", end_x, end_y, end_z) {
        return StatusCode::InvalidArgument;
    }
    if !require_positive("capsule radius", radius) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth
            .capsule_colliders
            .push(acacia_cloth::CapsuleColliderDef {
                start: glam::Vec3::new(start_x, start_y, start_z),
                end: glam::Vec3::new(end_x, end_y, end_z),
                radius,
            });
        StatusCode::Ok
    })
}

/// Add a sphere collider to the cloth.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_add_sphere_collider(
    entity: FfiEntity,
    x: f32,
    y: f32,
    z: f32,
    radius: f32,
) -> StatusCode {
    if !require_finite_vec3("sphere center", x, y, z) {
        return StatusCode::InvalidArgument;
    }
    if !require_positive("sphere radius", radius) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth
            .sphere_colliders
            .push(acacia_cloth::SphereColliderDef {
                center: glam::Vec3::new(x, y, z),
                radius,
            });
        StatusCode::Ok
    })
}
