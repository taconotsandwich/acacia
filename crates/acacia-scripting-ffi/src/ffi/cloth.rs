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
    if !(0.0..=1.0).contains(&value) {
        set_last_error("stretch stiffness must be in range 0..1");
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
    if !(0.0..=1.0).contains(&value) {
        set_last_error("bend stiffness must be in range 0..1");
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
    if !(0.0..=1.0).contains(&value) {
        set_last_error("damping must be in range 0..1");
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
    if !(0.0..=1.0).contains(&value) {
        set_last_error("friction must be in range 0..1");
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
    if value < 0.0 {
        set_last_error("self collision distance must be >= 0");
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
    if value < 0.0 {
        set_last_error("world collision distance must be >= 0");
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
/// Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_cloth_set_coefficients(
    entity: FfiEntity,
    data_ptr: *const f32,
    count: i32,
) -> StatusCode {
    if data_ptr.is_null() {
        set_last_error("null data pointer");
        return StatusCode::InvalidArgument;
    }
    if count < 0 {
        set_last_error("count must be >= 0");
        return StatusCode::InvalidArgument;
    }
    let count = count as usize;
    let data = unsafe { std::slice::from_raw_parts(data_ptr, count * 2) };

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
    if radius < 0.0 {
        set_last_error("capsule radius must be >= 0");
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
    if radius < 0.0 {
        set_last_error("sphere radius must be >= 0");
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
