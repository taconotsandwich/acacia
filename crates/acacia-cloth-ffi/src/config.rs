use acacia_cloth::{ClothData, ClothSkinningCoefficient, engine};
use acacia_ffi_abi::slice;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use glam::Vec3;

use super::common::{reject_error, write_cloth, write_cloth_infallible};

/// Set the stretch stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_stretch_stiffness(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_stretch_stiffness(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_stretch_stiffness(cloth, value),
            engine::apply_set_stretch_stiffness,
        )
    })
}

/// Set the bend stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_bend_stiffness(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_bend_stiffness(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_bend_stiffness(cloth, value),
            engine::apply_set_bend_stiffness,
        )
    })
}

/// Set the damping factor of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_damping(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_damping(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_damping(cloth, value),
            engine::apply_set_damping,
        )
    })
}

/// Set the external acceleration vector applied to the cloth.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_external_acceleration(entity: FfiEntity, x: f32, y: f32, z: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = Vec3::new(x, y, z);
        if let Err(err) = engine::check_set_external_acceleration(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_external_acceleration(cloth, value),
            engine::apply_set_external_acceleration,
        )
    })
}

/// Set whether gravity is applied to the cloth.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_use_gravity(entity: FfiEntity, use_gravity: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| write_cloth_infallible(entity, use_gravity != 0, engine::apply_set_use_gravity))
}

/// Set the friction coefficient of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_friction(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_friction(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_friction(cloth, value),
            engine::apply_set_friction,
        )
    })
}

/// Set the self-collision distance. 0 disables self-collision.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_self_collision_distance(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_self_collision_distance(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_self_collision_distance(cloth, value),
            engine::apply_set_self_collision_distance,
        )
    })
}

/// Set the world collision skin thickness.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_world_collision_distance(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_world_collision_distance(&ClothData::default(), value) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_world_collision_distance(cloth, value),
            engine::apply_set_world_collision_distance,
        )
    })
}

/// Set the solver frequency (number of substeps per simulation tick).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_solver_frequency(entity: FfiEntity, freq: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_solver_frequency(&ClothData::default(), freq) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_solver_frequency(cloth, freq),
            engine::apply_set_solver_frequency,
        )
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
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `data_ptr` as `count` `(max_distance,
        // collision_sphere_distance)` pairs of f32, which is the layout of
        // `[f32; 2]`.
        let data = match unsafe { slice(data_ptr.cast::<[f32; 2]>(), count) } {
            Ok(data) => data,
            Err(err) => return report("data_ptr", err),
        };
        let coefficients: Vec<ClothSkinningCoefficient> = data
            .iter()
            .map(|&[max_distance, collision_sphere_distance]| ClothSkinningCoefficient {
                max_distance,
                collision_sphere_distance,
            })
            .collect();
        let validated = match engine::check_set_coefficients(&ClothData::default(), coefficients) {
            Ok(validated) => validated,
            Err(err) => return reject_error(err),
        };
        write_cloth_infallible(entity, validated, engine::apply_set_coefficients)
    })
}
