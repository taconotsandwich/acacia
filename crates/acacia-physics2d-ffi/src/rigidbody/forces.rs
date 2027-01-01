use acacia_core::{Entity, Vector2};
use acacia_ffi_abi::In;
use acacia_physics2d::resources::ForceBuffer2D;
use acacia_scripting_core::ffi::validation::require_finite;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use super::access::{finite_vec2, write_resource};

/// Add to the buffer the next physics step drains once its bodies are built.
fn queue(entity: FfiEntity, push: impl FnOnce(&mut ForceBuffer2D, Entity) + Send + Sync + 'static) -> StatusCode {
    let entity = Entity::from(entity);
    write_resource(entity, "ForceBuffer2D resource not found", move |forces, _| {
        push(forces, entity)
    })
}

fn force_and_point(
    force: In<'_, FfiVec2>,
    parameter: &'static str,
    point: In<'_, FfiVec2>,
) -> Result<(Vector2, Vector2), StatusCode> {
    Ok((
        finite_vec2(force, parameter, parameter)?,
        finite_vec2(point, "point", "point")?,
    ))
}

/// Queue a continuous force for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_force(entity: FfiEntity, force: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| match finite_vec2(force, "force", "force") {
        Ok(force) => queue(entity, move |forces, entity| forces.add_force(entity, force)),
        Err(status) => status,
    })
}

/// Queue an instant impulse for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_impulse(entity: FfiEntity, impulse: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| match finite_vec2(impulse, "impulse", "impulse") {
        Ok(impulse) => queue(entity, move |forces, entity| forces.add_impulse(entity, impulse)),
        Err(status) => status,
    })
}

/// Queue a continuous torque (scalar in 2D).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_torque(entity: FfiEntity, torque: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| match require_finite(torque, "torque") {
        Ok(torque) => queue(entity, move |forces, entity| forces.add_torque(entity, torque)),
        Err(status) => status,
    })
}

/// Queue an instant torque impulse (scalar in 2D).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_torque_impulse(entity: FfiEntity, impulse: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| match require_finite(impulse, "torque impulse") {
        Ok(impulse) => queue(entity, move |forces, entity| forces.add_torque_impulse(entity, impulse)),
        Err(status) => status,
    })
}

/// Apply a continuous force at a world-space point on the 2D rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_force_at_point(
    entity: FfiEntity,
    force: In<'_, FfiVec2>,
    point: In<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| match force_and_point(force, "force", point) {
        Ok((force, point)) => queue(entity, move |forces, entity| {
            forces.add_force_at_point(entity, force, point)
        }),
        Err(status) => status,
    })
}

/// Apply an instant impulse at a world-space point on the 2D rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_impulse_at_point(
    entity: FfiEntity,
    impulse: In<'_, FfiVec2>,
    point: In<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| match force_and_point(impulse, "impulse", point) {
        Ok((impulse, point)) => queue(entity, move |forces, entity| {
            forces.add_impulse_at_point(entity, impulse, point)
        }),
        Err(status) => status,
    })
}
