use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode};

use super::vec3_from_ffi_checked;

/// Apply a continuous force to the rigidbody.
///
/// # Safety
///
/// `force` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_add_force(
    entity: FfiEntity,
    force: *const FfiVec3,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f_ffi = unsafe { *force };
    let f = match vec3_from_ffi_checked(f_ffi, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(buf) = world.get_resource_mut::<crate::ForceBuffer3D>() {
                buf.add_force(e, f);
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
        match world.get_resource_mut::<crate::ForceBuffer3D>() {
            Some(buf) => {
                buf.add_force(e, f);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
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

/// Apply an instant impulse to the rigidbody.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_add_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec3,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i_ffi = unsafe { *impulse };
    let i = match vec3_from_ffi_checked(i_ffi, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(buf) = world.get_resource_mut::<crate::ForceBuffer3D>() {
                buf.add_impulse(e, i);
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
        match world.get_resource_mut::<crate::ForceBuffer3D>() {
            Some(buf) => {
                buf.add_impulse(e, i);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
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

/// Apply a continuous torque to the rigidbody.
///
/// # Safety
///
/// `torque` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_add_torque(
    entity: FfiEntity,
    torque: *const FfiVec3,
) -> StatusCode {
    if torque.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let t_ffi = unsafe { *torque };
    let t = match vec3_from_ffi_checked(t_ffi, "torque") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(buf) = world.get_resource_mut::<crate::ForceBuffer3D>() {
                buf.add_torque(e, t);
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
        match world.get_resource_mut::<crate::ForceBuffer3D>() {
            Some(buf) => {
                buf.add_torque(e, t);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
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

/// Apply an instant torque impulse to the rigidbody.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec3`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_add_torque_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec3,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i_ffi = unsafe { *impulse };
    let i = match vec3_from_ffi_checked(i_ffi, "torque impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(buf) = world.get_resource_mut::<crate::ForceBuffer3D>() {
                buf.add_torque_impulse(e, i);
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
        match world.get_resource_mut::<crate::ForceBuffer3D>() {
            Some(buf) => {
                buf.add_torque_impulse(e, i);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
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

/// Apply a continuous force at a world-space point on the rigidbody.
///
/// # Safety
///
/// `force` and `point` must each point to a valid, readable `FfiVec3`. Neither
/// may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_add_force_at_point(
    entity: FfiEntity,
    force: *const FfiVec3,
    point: *const FfiVec3,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f_ffi = unsafe { *force };
    let p_ffi = unsafe { *point };
    let f = match vec3_from_ffi_checked(f_ffi, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p = match vec3_from_ffi_checked(p_ffi, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(buf) = world.get_resource_mut::<crate::ForceBuffer3D>() {
                buf.add_force_at_point(e, f, p);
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
        match world.get_resource_mut::<crate::ForceBuffer3D>() {
            Some(buf) => {
                buf.add_force_at_point(e, f, p);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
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

/// Apply an instant impulse at a world-space point on the rigidbody.
///
/// # Safety
///
/// `impulse` and `point` must each point to a valid, readable `FfiVec3`.
/// Neither may be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody3d_add_impulse_at_point(
    entity: FfiEntity,
    impulse: *const FfiVec3,
    point: *const FfiVec3,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i_ffi = unsafe { *impulse };
    let p_ffi = unsafe { *point };
    let i = match vec3_from_ffi_checked(i_ffi, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p = match vec3_from_ffi_checked(p_ffi, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if !world.is_alive(e) {
                return;
            }
            if let Some(buf) = world.get_resource_mut::<crate::ForceBuffer3D>() {
                buf.add_impulse_at_point(e, i, p);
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
        match world.get_resource_mut::<crate::ForceBuffer3D>() {
            Some(buf) => {
                buf.add_impulse_at_point(e, i, p);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer resource not found");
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
