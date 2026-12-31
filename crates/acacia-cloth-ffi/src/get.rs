use acacia_cloth::Cloth;
use acacia_ffi_abi::Out;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::{read_cloth, read_cloth_vec3};

/// Read the stretch stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_stretch_stiffness(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::stretch_stiffness))
}

/// Read the bend stiffness of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_bend_stiffness(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::bend_stiffness))
}

/// Read the damping factor of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_damping(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::damping))
}

/// Read the external acceleration vector applied to the cloth.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_external_acceleration(
    entity: FfiEntity,
    out_x: Out<'_, f32>,
    out_y: Out<'_, f32>,
    out_z: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth_vec3(entity, [out_x, out_y, out_z], Cloth::external_acceleration))
}

/// Read the gravity vector applied to the cloth while `use_gravity` is on.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_gravity(
    entity: FfiEntity,
    out_x: Out<'_, f32>,
    out_y: Out<'_, f32>,
    out_z: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth_vec3(entity, [out_x, out_y, out_z], Cloth::gravity))
}

/// Read whether gravity is applied to the cloth: 1 when it is, else 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_use_gravity(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, |cloth| u8::from(cloth.use_gravity())))
}

/// Read the friction coefficient of the cloth (0..1).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_friction(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::friction))
}

/// Read the self-collision distance. 0 means self-collision is off.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_self_collision_distance(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::self_collision_distance))
}

/// Read the world collision skin thickness.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_world_collision_distance(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::world_collision_distance))
}

/// Read the solver frequency (number of substeps per simulation tick).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_cloth_get_solver_frequency(entity: FfiEntity, out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_cloth(entity, out, Cloth::solver_frequency))
}
