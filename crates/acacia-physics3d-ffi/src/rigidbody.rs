use crate::ffi_types::FfiRigidbody3D;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_scripting_core::checked_write;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, FfiVec3};
use acacia_scripting_core::{StatusCode, report};

const RIGIDBODY_3D_OVERLAY_KEY: &str = "acacia.rigidbody3d.component";
const MISSING_RIGIDBODY_3D: &str = "entity has no Rigidbody3D";

/// Copy the entity's `Rigidbody3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get(entity: FfiEntity, out: Out<'_, FfiRigidbody3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<acacia_physics3d::Rigidbody3D>(e) {
                Some(rb) => {
                    // Read-through overlay: during deferred dispatch, return this
                    // script's own pending whole-rigidbody write so it observes its
                    // own writes within the same callback.
                    let ffi_rb = if acacia_scripting_core::script_commands::is_deferred() {
                        crate::overlays::overlay_get_rigidbody(e)
                            .or_else(|| {
                                acacia_scripting_core::script_commands::overlay_get_value::<
                                    acacia_physics3d::Rigidbody3D,
                                >(e, RIGIDBODY_3D_OVERLAY_KEY)
                                .map(crate::conversions::rigidbody_to_ffi)
                            })
                            .unwrap_or_else(|| crate::conversions::rigidbody_to_ffi(*rb))
                    } else {
                        crate::conversions::rigidbody_to_ffi(*rb)
                    };
                    out.write(ffi_rb);
                    StatusCode::Ok
                }
                None => {
                    set_last_error(MISSING_RIGIDBODY_3D);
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

/// Overwrite the entity's `Rigidbody3D` with the value at `data`.
/// If the entity does not have a `Rigidbody3D`, one is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_set(entity: FfiEntity, data: In<'_, FfiRigidbody3D>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi_rb = *data;
        let rb = match crate::conversions::rigidbody_from_ffi(ffi_rb) {
            Ok(rb) => rb,
            Err(status) => return status,
        };

        let e = acacia_core::Entity::from(entity);
        let existing = with_world(|world| {
            world.is_alive(e).then(|| {
                world
                    .get_component::<acacia_physics3d::Rigidbody3D>(e)
                    .map(|prev| *prev)
            })
        });
        if let Some(Some(Some(current))) = existing
            && current.body_type() == rb.body_type()
        {
            let status = checked_write::write_component(
                e,
                RIGIDBODY_3D_OVERLAY_KEY,
                MISSING_RIGIDBODY_3D,
                |cur| acacia_physics3d::engine::check_set_rigidbody_3d(cur, rb),
                acacia_physics3d::engine::apply_set_rigidbody_3d,
            );
            if status == StatusCode::Ok && acacia_scripting_core::script_commands::is_deferred() {
                crate::overlays::overlay_record_rigidbody(e, ffi_rb);
            }
            return status;
        }

        if acacia_scripting_core::script_commands::is_deferred() {
            crate::overlays::overlay_record_rigidbody(e, ffi_rb);
            acacia_scripting_core::script_commands::push_world_command(move |world| {
                if !world.is_alive(e) {
                    return;
                }
                if let Some(pw) = world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>()
                    && pw.has_body(e)
                {
                    pw.remove_body(e);
                }
                world.add_component(e, rb);
            });
            return StatusCode::Ok;
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(pw) = world.get_resource_mut::<acacia_physics3d::PhysicsWorld3D>()
                && pw.has_body(e)
            {
                pw.remove_body(e);
            }
            world.add_component(e, rb);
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

mod forces;
pub use forces::{
    acacia_rigidbody3d_add_force, acacia_rigidbody3d_add_force_at_point, acacia_rigidbody3d_add_impulse,
    acacia_rigidbody3d_add_impulse_at_point, acacia_rigidbody3d_add_torque, acacia_rigidbody3d_add_torque_impulse,
};

mod motion;
pub use motion::{
    acacia_rigidbody3d_get_angular_velocity, acacia_rigidbody3d_get_linear_velocity, acacia_rigidbody3d_move_position,
    acacia_rigidbody3d_move_rotation, acacia_rigidbody3d_set_angular_velocity, acacia_rigidbody3d_set_linear_velocity,
};

/// Get the mass of the rigidbody. Returns `mass_override` if set, else 1.0
/// (Rapier's default mass for a unit-density body).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_mass(entity: FfiEntity) -> f32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return 0.0;
            }
            if let Some(mass) = world
                .get_resource::<acacia_physics3d::PhysicsWorld3D>()
                .and_then(|pw| pw.mass(e))
            {
                return mass;
            }
            world
                .get_component::<acacia_physics3d::Rigidbody3D>(e)
                .map(|rb| rb.mass_override().unwrap_or(1.0))
                .unwrap_or(0.0)
        })
        .unwrap_or(0.0)
    })
}

/// Read the center of mass for the rigidbody.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_get_center_of_mass(entity: FfiEntity, out: Out<'_, FfiVec3>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(center) = world
                .get_resource::<acacia_physics3d::PhysicsWorld3D>()
                .and_then(|pw| pw.center_of_mass(e))
            {
                out.write(FfiVec3::from(center));
                return StatusCode::Ok;
            }
            match world.get_component::<acacia_ecs::transform3d::Transform3D>(e) {
                Some(t) => {
                    out.write(FfiVec3 {
                        x: t.local_position().x,
                        y: t.local_position().y,
                        z: t.local_position().z,
                    });
                }
                _ => {
                    out.write(FfiVec3 { x: 0.0, y: 0.0, z: 0.0 });
                }
            }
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

/// Query whether the rigidbody is sleeping.
///
/// Returns 1 if sleeping, 0 if awake or if no physics body exists.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_is_sleeping(entity: FfiEntity) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                return 0;
            }
            world
                .get_resource::<acacia_physics3d::PhysicsWorld3D>()
                .and_then(|pw| pw.is_sleeping(e))
                .map(u8::from)
                .unwrap_or(0)
        })
        .unwrap_or(0)
    })
}

/// Wake the rigidbody from sleep.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_wake_up(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
                    pw.wake_up(e);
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

/// Put the rigidbody to sleep.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody3d_sleep(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
                    pw.sleep(e);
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
