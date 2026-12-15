use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, StatusCode, report};

use acacia_scripting_core::ffi::validation::{require_finite_vec3, require_non_zero_quat};

/// Read the linear velocity of the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_linear_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_resource::<acacia_physics3d::PhysicsWorld3D>() {
                Some(pw) => match pw.linear_velocity(e) {
                    Some(v) => {
                        out.write(FfiVec3::from(v));
                        StatusCode::Ok
                    }
                    None => {
                        set_last_error("entity has no physics body");
                        StatusCode::ComponentNotFound
                    }
                },
                None => {
                    set_last_error("PhysicsWorld resource not found");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the linear velocity of the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_set_linear_velocity(entity: FfiEntity, velocity: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let velocity = match required(velocity) {
            Ok(velocity) => velocity,
            Err(err) => return report("velocity", err),
        };
        let v_ffi = *velocity;
        let v = match require_finite_vec3(glam::Vec3::from(v_ffi), "velocity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(pw) = world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                    pw.set_linear_velocity(e, v);
                }
            });
            return StatusCode::Ok;
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                Some(pw) => {
                    pw.set_linear_velocity(e, v);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("PhysicsWorld resource not found");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the angular velocity of the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_angular_velocity(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_resource::<acacia_physics3d::PhysicsWorld3D>() {
                Some(pw) => match pw.angular_velocity(e) {
                    Some(v) => {
                        out.write(FfiVec3::from(v));
                        StatusCode::Ok
                    }
                    None => {
                        set_last_error("entity has no physics body");
                        StatusCode::ComponentNotFound
                    }
                },
                None => {
                    set_last_error("PhysicsWorld resource not found");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the angular velocity of the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_set_angular_velocity(entity: FfiEntity, velocity: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let velocity = match required(velocity) {
            Ok(velocity) => velocity,
            Err(err) => return report("velocity", err),
        };
        let v_ffi = *velocity;
        let v = match require_finite_vec3(glam::Vec3::from(v_ffi), "angular velocity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(pw) = world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                    pw.set_angular_velocity(e, v);
                }
            });
            return StatusCode::Ok;
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                Some(pw) => {
                    pw.set_angular_velocity(e, v);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("PhysicsWorld resource not found");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Move a kinematic rigidbody to a target position on the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_move_position(entity: FfiEntity, target: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let target = match required(target) {
            Ok(target) => target,
            Err(err) => return report("target", err),
        };
        let target = *target;
        let target_vec = match require_finite_vec3(glam::Vec3::from(target), "target position") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(pw) = world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                    pw.move_position(e, target_vec);
                }
            });
            return StatusCode::Ok;
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                Some(pw) => {
                    if !pw.has_body(e) {
                        set_last_error("entity has no physics body");
                        return StatusCode::ComponentNotFound;
                    }
                    pw.move_position(e, target_vec);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("PhysicsWorld resource not found");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Rotate a kinematic rigidbody to a target rotation on the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_move_rotation(entity: FfiEntity, target: In<'_, FfiQuat>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let target = match required(target) {
            Ok(target) => target,
            Err(err) => return report("target", err),
        };
        let target = *target;
        let target_quat = match require_non_zero_quat(glam::Quat::from(target), "target rotation") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(pw) = world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                    pw.move_rotation(e, target_quat);
                }
            });
            return StatusCode::Ok;
        }
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>() {
                Some(pw) => {
                    if !pw.has_body(e) {
                        set_last_error("entity has no physics body");
                        return StatusCode::ComponentNotFound;
                    }
                    pw.move_rotation(e, target_quat);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("PhysicsWorld resource not found");
                    StatusCode::InternalError
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
