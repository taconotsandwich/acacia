use acacia_core::Entity;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use super::{entity_world_id, finite_scalar, vec2_from_ffi_checked};
use crate::ffi::physics2d::vec2_to_ffi;

/// Read the linear velocity from the live rapier body.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_get_linear_velocity(
    entity: FfiEntity,
    out: *mut FfiVec2,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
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
                unsafe { *out = vec2_to_ffi(v) };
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
}

/// Set the linear velocity on the live rapier body.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_set_linear_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec2,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v = unsafe { *velocity };
    let v_vec = match vec2_from_ffi_checked(v, "linear velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::SetLinearVelocity2D {
                entity: Entity::from(entity),
                velocity: [v.x, v.y],
            },
        );
        return StatusCode::Ok;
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
        if pw.lookup_body(e).is_none() {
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
}

/// Read the angular velocity (scalar in 2D) from the live rapier body.
///
/// # Safety
///
/// `out` must point to a valid, writable `f32`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_get_angular_velocity(
    entity: FfiEntity,
    out: *mut f32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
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
                unsafe { *out = av };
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
}

/// Set the angular velocity (scalar in 2D) on the live rapier body.
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_set_angular_velocity(
    entity: FfiEntity,
    velocity: f32,
) -> StatusCode {
    let velocity = match finite_scalar(velocity, "angular velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::SetAngularVelocity2D {
                entity: Entity::from(entity),
                velocity,
            },
        );
        return StatusCode::Ok;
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
        if pw.lookup_body(e).is_none() {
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
}
