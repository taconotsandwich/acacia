use acacia_scripting_core::abi::{In, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};

use acacia_scripting_core::ffi::validation::require_finite_vec3;

/// Apply a continuous force to the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_force(entity: FfiEntity, force: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let force = match required(force) {
            Ok(force) => force,
            Err(err) => return report("force", err),
        };
        let f_ffi = *force;
        let f = match require_finite_vec3(glam::Vec3::from(f_ffi), "force") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(buf) = world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
            match world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
    })
}

/// Apply an instant impulse to the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_impulse(entity: FfiEntity, impulse: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let impulse = match required(impulse) {
            Ok(impulse) => impulse,
            Err(err) => return report("impulse", err),
        };
        let i_ffi = *impulse;
        let i = match require_finite_vec3(glam::Vec3::from(i_ffi), "impulse") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(buf) = world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
            match world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
    })
}

/// Apply a continuous torque to the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_torque(entity: FfiEntity, torque: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let torque = match required(torque) {
            Ok(torque) => torque,
            Err(err) => return report("torque", err),
        };
        let t_ffi = *torque;
        let t = match require_finite_vec3(glam::Vec3::from(t_ffi), "torque") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(buf) = world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
            match world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
    })
}

/// Apply an instant torque impulse to the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_torque_impulse(entity: FfiEntity, impulse: In<'_, FfiVec3>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let impulse = match required(impulse) {
            Ok(impulse) => impulse,
            Err(err) => return report("impulse", err),
        };
        let i_ffi = *impulse;
        let i = match require_finite_vec3(glam::Vec3::from(i_ffi), "torque impulse") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(buf) = world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
            match world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
    })
}

/// Apply a continuous force at a world-space point on the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_force_at_point(
    entity: FfiEntity,
    force: In<'_, FfiVec3>,
    point: In<'_, FfiVec3>,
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
        let f_ffi = *force;
        let p_ffi = *point;
        let f = match require_finite_vec3(glam::Vec3::from(f_ffi), "force") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let p = match require_finite_vec3(glam::Vec3::from(p_ffi), "point") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(buf) = world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
            match world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
    })
}

/// Apply an instant impulse at a world-space point on the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_add_impulse_at_point(
    entity: FfiEntity,
    impulse: In<'_, FfiVec3>,
    point: In<'_, FfiVec3>,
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
        let i_ffi = *impulse;
        let p_ffi = *point;
        let i = match require_finite_vec3(glam::Vec3::from(i_ffi), "impulse") {
            Ok(value) => value,
            Err(status) => return status,
        };
        let p = match require_finite_vec3(glam::Vec3::from(p_ffi), "point") {
            Ok(value) => value,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            let e = acacia_core::Entity::from(entity);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(buf) = world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
            match world.get_resource_mut::<acacia_physics3d::ForceBuffer3D>() {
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
    })
}
