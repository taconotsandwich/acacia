use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::ffi::validation::require_non_zero_quat;
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, StatusCode, report};

use super::access::{finite_vec3, read_body, write_body};

fn write_velocity(out: Out<'_, FfiVec3>, velocity: Result<Option<Vector3>, StatusCode>) -> StatusCode {
    match velocity {
        Ok(velocity) => {
            out.write(FfiVec3::from(velocity.unwrap_or(Vector3::ZERO)));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Read the linear velocity of the rigidbody. Before its body is built this is
/// the velocity set for it, or zero when none was set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_linear_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        let velocity = read_body(
            entity,
            |body| body.linear_velocity,
            |physics| physics.linear_velocity(entity),
        );
        write_velocity(out, velocity)
    })
}

/// Set the linear velocity of the rigidbody. A body that isn't built starts
/// with it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_set_linear_velocity(entity: FfiEntity, velocity: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let velocity = match finite_vec3(velocity, "velocity", "velocity") {
            Ok(velocity) => velocity,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        write_body(
            entity,
            |body| {
                body.linear_velocity = Some(velocity);
                if velocity != Vector3::ZERO {
                    body.asleep = Some(false);
                }
            },
            move |physics| physics.set_linear_velocity(entity, velocity),
        )
    })
}

/// Read the angular velocity of the rigidbody. Before its body is built this is
/// the velocity set for it, or zero when none was set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_angular_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        let velocity = read_body(
            entity,
            |body| body.angular_velocity,
            |physics| physics.angular_velocity(entity),
        );
        write_velocity(out, velocity)
    })
}

/// Set the angular velocity of the rigidbody. A body that isn't built starts
/// with it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_set_angular_velocity(entity: FfiEntity, velocity: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let velocity = match finite_vec3(velocity, "velocity", "angular velocity") {
            Ok(velocity) => velocity,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        write_body(
            entity,
            |body| {
                body.angular_velocity = Some(velocity);
                if velocity != Vector3::ZERO {
                    body.asleep = Some(false);
                }
            },
            move |physics| physics.set_angular_velocity(entity, velocity),
        )
    })
}

/// Move a kinematic rigidbody to a target position on the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_move_position(entity: FfiEntity, target: In<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let target = match finite_vec3(target, "target", "target position") {
            Ok(target) => target,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        write_body(entity, |_| {}, move |physics| physics.move_position(entity, target))
    })
}

/// Rotate a kinematic rigidbody to a target rotation on the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_move_rotation(entity: FfiEntity, target: In<'_, FfiQuat>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let target = match required(target) {
            Ok(target) => require_non_zero_quat(Quaternion::from(*target), "target rotation"),
            Err(err) => return report("target", err),
        };
        let target = match target {
            Ok(target) => target,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        write_body(entity, |_| {}, move |physics| physics.move_rotation(entity, target))
    })
}

/// Write to `out` 1 when the rigidbody sleeps and 0 when it is awake. A body
/// that isn't built is awake unless it was put to sleep.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_is_sleeping(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        match read_body(entity, |body| body.asleep, |physics| physics.is_sleeping(entity)) {
            Ok(asleep) => {
                out.write(u8::from(asleep.unwrap_or(false)));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Wake the rigidbody from sleep. A body that isn't built starts awake.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_wake_up(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        write_body(
            entity,
            |body| body.asleep = Some(false),
            move |physics| physics.wake_up(entity),
        )
    })
}

/// Put the rigidbody to sleep, which stops it. A body that isn't built starts
/// asleep.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_sleep(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let entity = Entity::from(entity);
        write_body(
            entity,
            |body| {
                body.linear_velocity = Some(Vector3::ZERO);
                body.angular_velocity = Some(Vector3::ZERO);
                body.asleep = Some(true);
            },
            move |physics| physics.sleep(entity),
        )
    })
}
