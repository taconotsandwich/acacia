use acacia_cloth::{Cloth, engine};
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::{reject_error, write_cloth, write_cloth_infallible};

/// Set the stretch stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_stretch_stiffness(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(err) = engine::check_set_stretch_stiffness(&Cloth::default(), value) {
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
        if let Err(err) = engine::check_set_bend_stiffness(&Cloth::default(), value) {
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
        if let Err(err) = engine::check_set_damping(&Cloth::default(), value) {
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
        let value = Vector3::new(x, y, z);
        if let Err(err) = engine::check_set_external_acceleration(&Cloth::default(), value.to_glam()) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_external_acceleration(cloth, value.to_glam()),
            engine::apply_set_external_acceleration,
        )
    })
}

/// Set the gravity vector applied to the cloth while `use_gravity` is on.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_set_gravity(entity: FfiEntity, x: f32, y: f32, z: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let value = Vector3::new(x, y, z);
        if let Err(err) = engine::check_set_gravity(&Cloth::default(), value.to_glam()) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_gravity(cloth, value.to_glam()),
            engine::apply_set_gravity,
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
        if let Err(err) = engine::check_set_friction(&Cloth::default(), value) {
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
        if let Err(err) = engine::check_set_self_collision_distance(&Cloth::default(), value) {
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
        if let Err(err) = engine::check_set_world_collision_distance(&Cloth::default(), value) {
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
        if let Err(err) = engine::check_set_solver_frequency(&Cloth::default(), freq) {
            return reject_error(err);
        }
        write_cloth(
            entity,
            |cloth| engine::check_set_solver_frequency(cloth, freq),
            engine::apply_set_solver_frequency,
        )
    })
}
