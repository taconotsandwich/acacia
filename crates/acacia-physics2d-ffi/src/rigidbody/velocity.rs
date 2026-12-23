use acacia_core::Entity;
use acacia_ffi_abi::{ArgError, In, Out};
use acacia_scripting_core::ffi::validation::require_finite;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use glam::Vec2;

use super::access::{finite_vec2, read_body, write_body};

/// Read the linear velocity of the rigidbody. Before its body is built this is
/// the velocity set for it, or zero when none was set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_get_linear_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        match read_body(
            entity,
            |body| body.linear_velocity,
            |physics| physics.linear_velocity(entity),
        ) {
            Ok(velocity) => {
                out.write(FfiVec2::from(velocity.unwrap_or(Vec2::ZERO)));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the linear velocity of the rigidbody. A body that isn't built starts
/// with it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_set_linear_velocity(entity: FfiEntity, velocity: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let velocity = match finite_vec2(velocity, "velocity", "linear velocity") {
            Ok(velocity) => velocity,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        write_body(
            entity,
            |body| body.linear_velocity = Some(velocity),
            move |worlds, id| worlds.get_or_default(id).set_linear_velocity(entity, velocity),
        )
    })
}

/// Read the angular velocity (scalar in 2D) of the rigidbody. Before its body
/// is built this is the velocity set for it, or zero when none was set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_get_angular_velocity(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        let entity = Entity::from(entity);
        match read_body(
            entity,
            |body| body.angular_velocity,
            |physics| physics.angular_velocity(entity),
        ) {
            Ok(velocity) => {
                out.write(velocity.unwrap_or(0.0));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set the angular velocity (scalar in 2D) of the rigidbody. A body that isn't
/// built starts with it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_set_angular_velocity(entity: FfiEntity, velocity: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let velocity = match require_finite(velocity, "angular velocity") {
            Ok(velocity) => velocity,
            Err(status) => return status,
        };
        let entity = Entity::from(entity);
        write_body(
            entity,
            |body| body.angular_velocity = Some(velocity),
            move |worlds, id| worlds.get_or_default(id).set_angular_velocity(entity, velocity),
        )
    })
}
