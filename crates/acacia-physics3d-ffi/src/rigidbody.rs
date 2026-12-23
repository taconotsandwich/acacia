use crate::conversions::{rigidbody_from_ffi, rigidbody_to_ffi};
use crate::ffi_types::FfiRigidbody3D;
use acacia_core::Entity;
use acacia_ecs::transform3d::Transform3D;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics3d::engine::{apply_set_rigidbody_3d, check_set_rigidbody_3d};
use acacia_scripting_core::ffi::access::with_alive_entity;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, checked_write, report};
use glam::Vec3;

mod access;
use access::{MISSING_RIGIDBODY, RIGIDBODY_OVERLAY_KEY, read_body, rebuild_body, require_rigidbody};

mod forces;
pub use forces::{
    acacia_rigidbody3d_add_force, acacia_rigidbody3d_add_force_at_point, acacia_rigidbody3d_add_impulse,
    acacia_rigidbody3d_add_impulse_at_point, acacia_rigidbody3d_add_torque, acacia_rigidbody3d_add_torque_impulse,
};

mod motion;
pub use motion::{
    acacia_rigidbody3d_get_angular_velocity, acacia_rigidbody3d_get_linear_velocity, acacia_rigidbody3d_is_sleeping,
    acacia_rigidbody3d_move_position, acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_set_angular_velocity,
    acacia_rigidbody3d_set_linear_velocity, acacia_rigidbody3d_sleep, acacia_rigidbody3d_wake_up,
};

/// Copy the entity's `Rigidbody3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get(entity: FfiEntity, out: Out<'_, FfiRigidbody3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match require_rigidbody(Entity::from(entity)) {
            Ok(rigidbody) => {
                out.write(rigidbody_to_ffi(rigidbody));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Overwrite the entity's `Rigidbody3D` with the value at `data`. A change of
/// body type rebuilds the body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_set(entity: FfiEntity, data: In<'_, FfiRigidbody3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let next = match required(data) {
            Ok(data) => rigidbody_from_ffi(*data),
            Err(err) => return report("data", err),
        };
        let next = match next {
            Ok(rigidbody) => rigidbody,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        let current = match require_rigidbody(entity) {
            Ok(rigidbody) => rigidbody,
            Err(status) => return status,
        };
        let status = checked_write::write_component(
            entity,
            RIGIDBODY_OVERLAY_KEY,
            MISSING_RIGIDBODY,
            |current| check_set_rigidbody_3d(current, next),
            apply_set_rigidbody_3d,
        );
        if status != StatusCode::Ok || current.body_type() == next.body_type() {
            return status;
        }
        rebuild_body(entity)
    })
}

/// Read the mass of the rigidbody: that of its body, or before the body is
/// built the component's `mass_override`, or 1 when it has none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_mass(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        let mass = read_body(entity, |_| None, |physics| physics.mass(entity)).and_then(|mass| match mass {
            Some(mass) => Ok(mass),
            None => require_rigidbody(entity).map(|rigidbody| rigidbody.mass_override().unwrap_or(1.0)),
        });
        match mass {
            Ok(mass) => {
                out.write(mass);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Read the center of mass of the rigidbody: that of its body, or the entity's
/// local position before the body is built.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_center_of_mass(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        let center = read_body(entity, |_| None, |physics| physics.center_of_mass(entity)).and_then(|center| {
            let Some(center) = center else {
                return with_alive_entity(entity, |world, entity| {
                    Ok(world
                        .get_component::<Transform3D>(entity)
                        .map_or(Vec3::ZERO, |transform| transform.local_position()))
                });
            };
            Ok(center)
        });
        match center {
            Ok(center) => {
                out.write(FfiVec3::from(center));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
