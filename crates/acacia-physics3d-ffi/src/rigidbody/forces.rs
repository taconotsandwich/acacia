use acacia_core::{Entity, Vector3};
use acacia_ffi_abi::In;
use acacia_physics3d::ForceBuffer3D;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

use super::access::{finite_vec3, write_resource};

/// Add to the buffer the next physics step drains once its bodies are built.
fn queue(entity: FfiEntity, push: impl FnOnce(&mut ForceBuffer3D, Entity) + Send + Sync + 'static) -> StatusCode {
    let entity = Entity::from(entity);
    write_resource(entity, "ForceBuffer3D resource not found", move |forces| {
        push(forces, entity)
    })
}

fn force_and_point(
    force: In<'_, FfiVec3>,
    parameter: &'static str,
    point: In<'_, FfiVec3>,
) -> Result<(Vector3, Vector3), StatusCode> {
    Ok((
        finite_vec3(force, parameter, parameter)?,
        finite_vec3(point, "point", "point")?,
    ))
}

/// Queue a continuous force for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_force(entity: FfiEntity, force: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| match finite_vec3(force, "force", "force") {
        Ok(force) => queue(entity, move |forces, entity| forces.add_force(entity, force)),
        Err(status) => status,
    })
}

/// Queue an instant impulse for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_impulse(entity: FfiEntity, impulse: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| match finite_vec3(impulse, "impulse", "impulse") {
        Ok(impulse) => queue(entity, move |forces, entity| forces.add_impulse(entity, impulse)),
        Err(status) => status,
    })
}

/// Queue a continuous torque for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_torque(entity: FfiEntity, torque: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| match finite_vec3(torque, "torque", "torque") {
        Ok(torque) => queue(entity, move |forces, entity| forces.add_torque(entity, torque)),
        Err(status) => status,
    })
}

/// Queue an instant torque impulse for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_torque_impulse(entity: FfiEntity, impulse: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| match finite_vec3(impulse, "impulse", "torque impulse") {
        Ok(impulse) => queue(entity, move |forces, entity| forces.add_torque_impulse(entity, impulse)),
        Err(status) => status,
    })
}

/// Queue a continuous force at a world-space point for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_force_at_point(
    entity: FfiEntity,
    force: In<'_, FfiVec3>,
    point: In<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| match force_and_point(force, "force", point) {
        Ok((force, point)) => queue(entity, move |forces, entity| {
            forces.add_force_at_point(entity, force, point)
        }),
        Err(status) => status,
    })
}

/// Queue an instant impulse at a world-space point for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_impulse_at_point(
    entity: FfiEntity,
    impulse: In<'_, FfiVec3>,
    point: In<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| match force_and_point(impulse, "impulse", point) {
        Ok((impulse, point)) => queue(entity, move |forces, entity| {
            forces.add_impulse_at_point(entity, impulse, point)
        }),
        Err(status) => status,
    })
}
