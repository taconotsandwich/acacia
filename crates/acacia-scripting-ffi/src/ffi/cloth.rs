use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

/// Helper: access the ClothData component mutably, returning appropriate error codes.
fn with_cloth_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut acacia_cloth::ClothData) -> StatusCode,
{
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<acacia_cloth::ClothData>(e) {
            Some(cloth) => f(cloth),
            None => {
                set_last_error("entity has no Cloth component");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn require_unit_interval(name: &str, value: f32) -> bool {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        set_last_error(&format!("{name} must be finite and in range 0..1"));
        return false;
    }
    true
}

fn require_non_negative(name: &str, value: f32) -> bool {
    if !value.is_finite() || value < 0.0 {
        set_last_error(&format!("{name} must be finite and >= 0"));
        return false;
    }
    true
}

fn require_positive(name: &str, value: f32) -> bool {
    if !value.is_finite() || value <= 0.0 {
        set_last_error(&format!("{name} must be finite and > 0"));
        return false;
    }
    true
}

fn require_finite_vec3(name: &str, x: f32, y: f32, z: f32) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        set_last_error(&format!("{name} must contain only finite values"));
        return false;
    }
    true
}

/// Set the stretch stiffness of the cloth (0..1).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_stretch_stiffness(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if !require_unit_interval("stretch stiffness", value) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.stretch_stiffness = value;
        StatusCode::Ok
    })
}

/// Set the bend stiffness of the cloth (0..1).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_bend_stiffness(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if !require_unit_interval("bend stiffness", value) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.bend_stiffness = value;
        StatusCode::Ok
    })
}

/// Set the damping factor of the cloth (0..1).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_damping(entity: FfiEntity, value: f32) -> StatusCode {
    if !require_unit_interval("damping", value) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.damping = value;
        StatusCode::Ok
    })
}

/// Set the external acceleration vector applied to the cloth.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_external_acceleration(
    entity: FfiEntity,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    if !require_finite_vec3("external acceleration", x, y, z) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.external_acceleration = glam::Vec3::new(x, y, z);
        StatusCode::Ok
    })
}

/// Set whether gravity is applied to the cloth.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_use_gravity(
    entity: FfiEntity,
    use_gravity: u8,
) -> StatusCode {
    with_cloth_mut(entity, |cloth| {
        cloth.use_gravity = use_gravity != 0;
        StatusCode::Ok
    })
}

/// Set the friction coefficient of the cloth (0..1).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_friction(entity: FfiEntity, value: f32) -> StatusCode {
    if !require_unit_interval("friction", value) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.friction = value;
        StatusCode::Ok
    })
}

/// Set the self-collision distance. 0 disables self-collision.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_self_collision_distance(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if !require_non_negative("self collision distance", value) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.self_collision_distance = value;
        StatusCode::Ok
    })
}

/// Set the world collision skin thickness.
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_world_collision_distance(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    if !require_non_negative("world collision distance", value) {
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.world_collision_distance = value;
        StatusCode::Ok
    })
}

/// Set the solver frequency (number of substeps per simulation tick).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_solver_frequency(
    entity: FfiEntity,
    freq: u32,
) -> StatusCode {
    if freq == 0 {
        set_last_error("solver frequency must be > 0");
        return StatusCode::InvalidArgument;
    }
    with_cloth_mut(entity, |cloth| {
        cloth.solver_frequency = freq;
        StatusCode::Ok
    })
}

/// Set the per-vertex skinning coefficients.
///
/// Each coefficient is 2 consecutive f32 values: `(max_distance, collision_sphere_distance)`.
///
/// # Safety
///
/// `data_ptr` must point to a valid array of at least `count * 2` f32 values.
/// Must not be null unless `count` is zero.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_coefficients(
    entity: FfiEntity,
    data_ptr: *const f32,
    count: i32,
) -> StatusCode {
    if count < 0 {
        set_last_error("count must be >= 0");
        return StatusCode::InvalidArgument;
    }
    let count = count as usize;
    let data = if count == 0 {
        &[][..]
    } else {
        if data_ptr.is_null() {
            set_last_error("null data pointer");
            return StatusCode::InvalidArgument;
        }
        let Some(float_count) = count.checked_mul(2) else {
            set_last_error("coefficient count overflow");
            return StatusCode::InvalidArgument;
        };
        unsafe { std::slice::from_raw_parts(data_ptr, float_count) }
    };

    for i in 0..count {
        if !require_non_negative("max distance", data[i * 2]) {
            return StatusCode::InvalidArgument;
        }
        if !require_non_negative("collision sphere distance", data[i * 2 + 1]) {
            return StatusCode::InvalidArgument;
        }
    }

    with_cloth_mut(entity, |cloth| {
        cloth.coefficients.clear();
        cloth.coefficients.reserve(count);
        for i in 0..count {
            cloth
                .coefficients
                .push(acacia_cloth::ClothSkinningCoefficient {
                    max_distance: data[i * 2],
                    collision_sphere_distance: data[i * 2 + 1],
                });
        }
        StatusCode::Ok
    })
}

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

#[cfg(test)]
mod tests {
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
}
