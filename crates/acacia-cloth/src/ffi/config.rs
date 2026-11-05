use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::generate::apply_pinning;
use crate::ClothSkinningCoefficient;

use super::common::{
    require_finite_vec3, require_non_negative, require_unit_interval, with_cloth_mut,
};

/// Set the stretch stiffness of the cloth (0..1).
///
/// # Safety
///
/// The world pointer must be set before calling this function.
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
#[unsafe(no_mangle)]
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
/// A `max_distance` of 0 pins that vertex, so the pinned set is re-derived here
/// rather than only at generation time: a script that pins a hanging edge sees
/// it hold on the next tick.
///
/// # Safety
///
/// `data_ptr` must point to a valid array of at least `count * 2` f32 values.
/// Must not be null unless `count` is zero.
#[unsafe(no_mangle)]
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
            cloth.coefficients.push(ClothSkinningCoefficient {
                max_distance: data[i * 2],
                collision_sphere_distance: data[i * 2 + 1],
            });
        }
        apply_pinning(cloth);
        StatusCode::Ok
    })
}
