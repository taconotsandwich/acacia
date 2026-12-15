use acacia_cloth::ClothSkinningCoefficient;
use acacia_cloth::generate::apply_pinning;
use acacia_scripting_core::abi::slice;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::common::{require_finite_vec3, require_non_negative, require_unit_interval, with_cloth_mut};

/// Set the stretch stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_stretch_stiffness(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_unit_interval("stretch stiffness", value) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.stretch_stiffness = value;
            StatusCode::Ok
        })
    })
}

/// Set the bend stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_bend_stiffness(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_unit_interval("bend stiffness", value) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.bend_stiffness = value;
            StatusCode::Ok
        })
    })
}

/// Set the damping factor of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_damping(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_unit_interval("damping", value) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.damping = value;
            StatusCode::Ok
        })
    })
}

/// Set the external acceleration vector applied to the cloth.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_external_acceleration(entity: FfiEntity, x: f32, y: f32, z: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_finite_vec3("external acceleration", x, y, z) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.external_acceleration = glam::Vec3::new(x, y, z);
            StatusCode::Ok
        })
    })
}

/// Set whether gravity is applied to the cloth.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_use_gravity(entity: FfiEntity, use_gravity: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        with_cloth_mut(entity, |cloth| {
            cloth.use_gravity = use_gravity != 0;
            StatusCode::Ok
        })
    })
}

/// Set the friction coefficient of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_friction(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_unit_interval("friction", value) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.friction = value;
            StatusCode::Ok
        })
    })
}

/// Set the self-collision distance. 0 disables self-collision.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_self_collision_distance(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_non_negative("self collision distance", value) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.self_collision_distance = value;
            StatusCode::Ok
        })
    })
}

/// Set the world collision skin thickness.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_world_collision_distance(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if !require_non_negative("world collision distance", value) {
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.world_collision_distance = value;
            StatusCode::Ok
        })
    })
}

/// Set the solver frequency (number of substeps per simulation tick).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_solver_frequency(entity: FfiEntity, freq: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if freq == 0 {
            set_last_error("solver frequency must be > 0");
            return StatusCode::InvalidArgument;
        }
        with_cloth_mut(entity, |cloth| {
            cloth.solver_frequency = freq;
            StatusCode::Ok
        })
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
/// Unless `count` is zero, `data_ptr` must point to `count * 2` readable f32
/// values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_cloth_set_coefficients(
    entity: FfiEntity,
    data_ptr: *const f32,
    count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `data_ptr` as `count` `(max_distance,
        // collision_sphere_distance)` pairs of f32, which is the layout of
        // `[f32; 2]`.
        let data = match unsafe { slice(data_ptr.cast::<[f32; 2]>(), count) } {
            Ok(data) => data,
            Err(err) => return report("data_ptr", err),
        };

        for &[max_distance, collision_sphere_distance] in data {
            if !require_non_negative("max distance", max_distance) {
                return StatusCode::InvalidArgument;
            }
            if !require_non_negative("collision sphere distance", collision_sphere_distance) {
                return StatusCode::InvalidArgument;
            }
        }

        with_cloth_mut(entity, |cloth| {
            cloth.coefficients.clear();
            cloth
                .coefficients
                .extend(
                    data.iter()
                        .map(|&[max_distance, collision_sphere_distance]| ClothSkinningCoefficient {
                            max_distance,
                            collision_sphere_distance,
                        }),
                );
            apply_pinning(cloth);
            StatusCode::Ok
        })
    })
}
