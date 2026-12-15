use acacia_core::Entity;
use acacia_physics2d::resources::ForceBuffer2D;
use acacia_scripting_core::abi::{In, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};

use acacia_scripting_core::ffi::validation::{require_finite, require_finite_vec2};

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

/// Queue a force-buffer write for the phase-boundary flush. The buffer is only
/// looked up when the command runs, so a world without a `ForceBuffer2D`
/// silently drops the entry -- the same outcome the immediate path reports as
/// `InternalError`, minus a diagnostic no script can observe mid-dispatch.
fn defer_force_entry<F: FnOnce(&mut ForceBuffer2D) + Send + Sync + 'static>(entity: Entity, push: F) -> StatusCode {
    acacia_scripting_core::script_commands::push_world_command(move |world| {
        if !world.is_alive(entity) {
            return;
        }
        if let Some(buf) = world.get_resource_mut::<ForceBuffer2D>() {
            push(buf);
        }
    });
    StatusCode::Ok
}

/// Queue a continuous force for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_force(entity: FfiEntity, force: In<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let force = match required(force) {
            Ok(force) => force,
            Err(err) => return report("force", err),
        };
        let f = *force;
        let f_vec = match require_finite_vec2(glam::Vec2::from(f), "force") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_force_entry(e, move |buf| buf.add_force(e, f_vec));
        }
        push_force_entry(e, |buf| {
            buf.add_force(e, f_vec);
        })
    })
}

/// Queue an instant impulse for the next physics step.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_impulse(entity: FfiEntity, impulse: In<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let impulse = match required(impulse) {
            Ok(impulse) => impulse,
            Err(err) => return report("impulse", err),
        };
        let i = *impulse;
        let i_vec = match require_finite_vec2(glam::Vec2::from(i), "impulse") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_force_entry(e, move |buf| buf.add_impulse(e, i_vec));
        }
        push_force_entry(e, |buf| {
            buf.add_impulse(e, i_vec);
        })
    })
}

/// Queue a continuous torque (scalar in 2D).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_torque(entity: FfiEntity, torque: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let torque = match require_finite(torque, "torque") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_force_entry(e, move |buf| buf.add_torque(e, torque));
        }
        push_force_entry(e, |buf| {
            buf.add_torque(e, torque);
        })
    })
}

/// Queue an instant torque impulse (scalar in 2D).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_add_torque_impulse(entity: FfiEntity, impulse: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let impulse = match require_finite(impulse, "torque impulse") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_force_entry(e, move |buf| buf.add_torque_impulse(e, impulse));
        }
        push_force_entry(e, |buf| {
            buf.add_torque_impulse(e, impulse);
        })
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
    acacia_scripting_core::abi::guard(|| {
        let force = match required(force) {
            Ok(force) => force,
            Err(err) => return report("force", err),
        };
        let point = match required(point) {
            Ok(point) => point,
            Err(err) => return report("point", err),
        };
        let f = *force;
        let p = *point;
        let f_vec = match require_finite_vec2(glam::Vec2::from(f), "force") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let p_vec = match require_finite_vec2(glam::Vec2::from(p), "point") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_force_entry(e, move |buf| buf.add_force_at_point(e, f_vec, p_vec));
        }
        push_force_entry(e, |buf| {
            buf.add_force_at_point(e, f_vec, p_vec);
        })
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
    acacia_scripting_core::abi::guard(|| {
        let impulse = match required(impulse) {
            Ok(impulse) => impulse,
            Err(err) => return report("impulse", err),
        };
        let point = match required(point) {
            Ok(point) => point,
            Err(err) => return report("point", err),
        };
        let i = *impulse;
        let p = *point;
        let i_vec = match require_finite_vec2(glam::Vec2::from(i), "impulse") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let p_vec = match require_finite_vec2(glam::Vec2::from(p), "point") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let e = Entity::from(entity);
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_force_entry(e, move |buf| buf.add_impulse_at_point(e, i_vec, p_vec));
        }
        push_force_entry(e, |buf| {
            buf.add_impulse_at_point(e, i_vec, p_vec);
        })
    })
}
