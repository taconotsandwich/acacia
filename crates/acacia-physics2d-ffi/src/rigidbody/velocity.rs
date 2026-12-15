use acacia_core::Entity;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};

use super::{defer_body_write, entity_world_id};
use acacia_scripting_core::ffi::validation::{require_finite, require_finite_vec2};

/// Read the linear velocity from the live rapier body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_get_linear_velocity(entity: FfiEntity, out: Out<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let world_id = entity_world_id(world, e);
            let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() else {
                set_last_error("PhysicsWorlds2D resource not found");
                return StatusCode::InternalError;
            };
            let Some(pw) = worlds.get(world_id) else {
                set_last_error("entity's physics world has not been created");
                return StatusCode::ComponentNotFound;
            };
            match pw.linear_velocity(e) {
                Some(v) => {
                    out.write(FfiVec2::from(v));
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no 2D physics body");
                    StatusCode::ComponentNotFound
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

/// Set the linear velocity on the live rapier body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_set_linear_velocity(entity: FfiEntity, velocity: In<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let velocity = match required(velocity) {
            Ok(velocity) => velocity,
            Err(err) => return report("velocity", err),
        };
        let v = *velocity;
        let v_vec = match require_finite_vec2(glam::Vec2::from(v), "linear velocity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_body_write(Entity::from(entity), move |pw, e| {
                pw.set_linear_velocity(e, v_vec);
            });
        }
        match with_world_mut(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let world_id = entity_world_id(world, e);
            let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
                set_last_error("PhysicsWorlds2D resource not found");
                return StatusCode::InternalError;
            };
            let Some(pw) = worlds.get_mut(world_id) else {
                set_last_error("entity's physics world has not been created");
                return StatusCode::ComponentNotFound;
            };
            if !pw.has_body(e) {
                set_last_error("entity has no 2D physics body");
                return StatusCode::ComponentNotFound;
            }
            pw.set_linear_velocity(e, v_vec);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Read the angular velocity (scalar in 2D) from the live rapier body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_get_angular_velocity(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let world_id = entity_world_id(world, e);
            let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() else {
                set_last_error("PhysicsWorlds2D resource not found");
                return StatusCode::InternalError;
            };
            let Some(pw) = worlds.get(world_id) else {
                set_last_error("entity's physics world has not been created");
                return StatusCode::ComponentNotFound;
            };
            match pw.angular_velocity(e) {
                Some(av) => {
                    out.write(av);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("entity has no 2D physics body");
                    StatusCode::ComponentNotFound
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

/// Set the angular velocity (scalar in 2D) on the live rapier body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_set_angular_velocity(entity: FfiEntity, velocity: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let velocity = match require_finite(velocity, "angular velocity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_body_write(Entity::from(entity), move |pw, e| {
                pw.set_angular_velocity(e, velocity);
            });
        }
        match with_world_mut(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let world_id = entity_world_id(world, e);
            let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
                set_last_error("PhysicsWorlds2D resource not found");
                return StatusCode::InternalError;
            };
            let Some(pw) = worlds.get_mut(world_id) else {
                set_last_error("entity's physics world has not been created");
                return StatusCode::ComponentNotFound;
            };
            if !pw.has_body(e) {
                set_last_error("entity has no 2D physics body");
                return StatusCode::ComponentNotFound;
            }
            pw.set_angular_velocity(e, velocity);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}
