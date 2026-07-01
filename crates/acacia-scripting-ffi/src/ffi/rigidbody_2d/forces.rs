use acacia_core::Entity;
use acacia_physics2d::resources::ForceBuffer2D;
use acacia_physics2d::ForceMode2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use super::{finite_scalar, force_mode_from_ffi, vec2_from_ffi_checked};

fn push_force_entry<F: FnOnce(&mut ForceBuffer2D)>(entity: Entity, push: F) -> StatusCode {
    match with_world_mut(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_resource_mut::<ForceBuffer2D>() {
            Some(buf) => {
                push(buf);
                StatusCode::Ok
            }
            None => {
                set_last_error("ForceBuffer2D resource not found");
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

/// Queue a force (or impulse, depending on `mode`) for the next physics step.
///
/// `mode` is one of:
/// * 0 - `ForceMode2D::Force` (continuous force).
/// * 1 - `ForceMode2D::Impulse` (instant impulse).
///
/// # Safety
///
/// `force` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_force(
    entity: FfiEntity,
    force: *const FfiVec2,
    mode: u8,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f = unsafe { *force };
    let f_vec = match vec2_from_ffi_checked(f, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let mode = match force_mode_from_ffi(mode) {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyForce2D {
                entity: Entity::from(entity),
                force: [f.x, f.y],
                mode,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add(Entity::from(entity), f_vec, mode);
    })
}

/// Queue an instant impulse. Equivalent to `apply_force` with mode = Impulse.
///
/// # Safety
///
/// `impulse` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_impulse(
    entity: FfiEntity,
    impulse: *const FfiVec2,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i = unsafe { *impulse };
    let i_vec = match vec2_from_ffi_checked(i, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyForce2D {
                entity: Entity::from(entity),
                force: [i.x, i.y],
                mode: ForceMode2D::Impulse,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_impulse(Entity::from(entity), i_vec);
    })
}

/// Queue a continuous torque (scalar in 2D).
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_apply_torque(entity: FfiEntity, torque: f32) -> StatusCode {
    let torque = match finite_scalar(torque, "torque") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyTorque2D {
                entity: Entity::from(entity),
                torque,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_torque(Entity::from(entity), torque);
    })
}

/// Queue an instant torque impulse (scalar in 2D).
#[no_mangle]
pub extern "C" fn acacia_rigidbody2d_apply_torque_impulse(
    entity: FfiEntity,
    impulse: f32,
) -> StatusCode {
    let impulse = match finite_scalar(impulse, "torque impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyTorqueImpulse2D {
                entity: Entity::from(entity),
                impulse,
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_torque_impulse(Entity::from(entity), impulse);
    })
}

/// Apply a continuous force at a world-space point on the 2D rigidbody.
///
/// # Safety
///
/// `force` and `point` must each point to a valid, readable `FfiVec2`. Neither
/// may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_force_at_point(
    entity: FfiEntity,
    force: *const FfiVec2,
    point: *const FfiVec2,
) -> StatusCode {
    if force.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let f = unsafe { *force };
    let p = unsafe { *point };
    let f_vec = match vec2_from_ffi_checked(f, "force") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p_vec = match vec2_from_ffi_checked(p, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyForceAtPoint2D {
                entity: Entity::from(entity),
                force: [f.x, f.y],
                point: [p.x, p.y],
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_force_at_point(Entity::from(entity), f_vec, p_vec);
    })
}

/// Apply an instant impulse at a world-space point on the 2D rigidbody.
///
/// # Safety
///
/// `impulse` and `point` must each point to a valid, readable `FfiVec2`.
/// Neither may be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_rigidbody2d_apply_impulse_at_point(
    entity: FfiEntity,
    impulse: *const FfiVec2,
    point: *const FfiVec2,
) -> StatusCode {
    if impulse.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    if point.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let i = unsafe { *impulse };
    let p = unsafe { *point };
    let i_vec = match vec2_from_ffi_checked(i, "impulse") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let p_vec = match vec2_from_ffi_checked(p, "point") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        crate::domain_commands::push_domain_command(
            crate::domain_commands::Physics2dCommand::ApplyImpulseAtPoint2D {
                entity: Entity::from(entity),
                impulse: [i.x, i.y],
                point: [p.x, p.y],
            },
        );
        return StatusCode::Ok;
    }
    push_force_entry(Entity::from(entity), |buf| {
        buf.add_impulse_at_point(Entity::from(entity), i_vec, p_vec);
    })
}
