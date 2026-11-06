use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiQuat, FfiVec3, StatusCode};

use super::{quat_from_ffi_checked, vec3_from_ffi_checked};

/// Read the linear velocity of the rigidbody.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_get_velocity(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource::<crate::PhysicsWorld3D>() {
            Some(pw) => match pw.get_velocity(e) {
                Some(v) => {
                    unsafe { *out = FfiVec3::from(v) };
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
}

/// Set the linear velocity of the rigidbody.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_set_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec3,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v_ffi = unsafe { *velocity };
    let v = match vec3_from_ffi_checked(v_ffi, "velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(pw) = world.get_resource_mut::<crate::PhysicsWorld3D>() {
                pw.set_velocity(e, v);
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
        match world.get_resource_mut::<crate::PhysicsWorld3D>() {
            Some(pw) => {
                pw.set_velocity(e, v);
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
}

/// Read the angular velocity of the rigidbody.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_get_angular_velocity(
    entity: FfiEntity,
    out: *mut FfiVec3,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource::<crate::PhysicsWorld3D>() {
            Some(pw) => match pw.get_angular_velocity(e) {
                Some(v) => {
                    unsafe { *out = FfiVec3::from(v) };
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
}

/// Set the angular velocity of the rigidbody.
///
/// # Safety
///
/// `velocity` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_set_angular_velocity(
    entity: FfiEntity,
    velocity: *const FfiVec3,
) -> StatusCode {
    if velocity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let v_ffi = unsafe { *velocity };
    let v = match vec3_from_ffi_checked(v_ffi, "angular velocity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(pw) = world.get_resource_mut::<crate::PhysicsWorld3D>() {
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
        match world.get_resource_mut::<crate::PhysicsWorld3D>() {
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
}

/// Move a kinematic rigidbody to a target position on the next physics step.
///
/// # Safety
///
/// `target` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_move_position(
    entity: FfiEntity,
    target: *const FfiVec3,
) -> StatusCode {
    if target.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let target = unsafe { *target };
    let target_vec = match vec3_from_ffi_checked(target, "target position") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(pw) = world.get_resource_mut::<crate::PhysicsWorld3D>() {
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
        match world.get_resource_mut::<crate::PhysicsWorld3D>() {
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
}

/// Rotate a kinematic rigidbody to a target rotation on the next physics step.
///
/// # Safety
///
/// `target` must point to a valid, readable `FfiQuat`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_move_rotation(
    entity: FfiEntity,
    target: *const FfiQuat,
) -> StatusCode {
    if target.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let target = unsafe { *target };
    let target_quat = match quat_from_ffi_checked(target, "target rotation") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(pw) = world.get_resource_mut::<crate::PhysicsWorld3D>() {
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
        match world.get_resource_mut::<crate::PhysicsWorld3D>() {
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
}
