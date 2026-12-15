use acacia_core::Entity;
use acacia_physics2d::resources::PhysicsWorlds2D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{defer_body_write, entity_world_id};

/// Wake a sleeping rigid body.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_rigidbody2d_wake_up(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_body_write(Entity::from(entity), |pw, e| pw.wake_up(e));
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
            pw.wake_up(e);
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
