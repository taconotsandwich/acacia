use std::collections::HashMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_physics2d::{PhysicsSettings2D, PhysicsWorlds2D, WorldId2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{with_world_status, write_world_status};
use acacia_scripting_core::ffi::validation::require_finite_vec2;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_read_value, overlay_update_value, push_world_command,
};
use acacia_scripting_core::{FfiVec2, StatusCode, report};
use glam::Vec2;

/// Overlay entry under [`Entity::PLACEHOLDER`] for the gravity a script set
/// during a deferred dispatch.
const GRAVITY_OVERLAY_KEY: &str = "acacia.physics2d.gravity";

/// Gravity a script set, by physics world.
type WrittenGravity = HashMap<WorldId2D, Vec2>;

/// Read the current gravity vector for `world_id`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_get_gravity(world_id: u32, out_gravity: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_gravity.is_null() {
            return report("out_gravity", ArgError::Null { len: None });
        }
        match gravity(WorldId2D(world_id)) {
            Ok(gravity) => {
                out_gravity.write(FfiVec2::from(gravity));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

fn gravity(id: WorldId2D) -> Result<Vec2, StatusCode> {
    if is_deferred()
        && let Some(Some(gravity)) =
            overlay_read_value(Entity::PLACEHOLDER, GRAVITY_OVERLAY_KEY, |written: &WrittenGravity| {
                written.get(&id).copied()
            })
    {
        return Ok(gravity);
    }
    with_world_status(|world| {
        if let Some(worlds) = world.get_resource::<PhysicsWorlds2D>()
            && let Some(physics) = worlds.get(id)
        {
            return Ok(physics.gravity);
        }
        // World 0 takes its gravity from the settings when it is created.
        if id == WorldId2D::default()
            && let Some(settings) = world.get_resource::<PhysicsSettings2D>()
        {
            return Ok(settings.gravity);
        }
        set_last_error("physics world not initialized for the given world id");
        Err(StatusCode::ComponentNotFound)
    })
}

/// Set the gravity vector for `world_id`, which creates the world. When
/// `world_id == 0`, also updates `PhysicsSettings2D.gravity` so future worlds
/// inherit the new value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_set_gravity(world_id: u32, gravity: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let gravity = match required(gravity) {
            Ok(gravity) => require_finite_vec2(Vec2::from(*gravity), "2D gravity"),
            Err(err) => return report("gravity", err),
        };
        match gravity.and_then(|gravity| write_gravity(WorldId2D(world_id), gravity)) {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

fn write_gravity(id: WorldId2D, gravity: Vec2) -> Result<(), StatusCode> {
    with_world_status(|world| match world.get_resource::<PhysicsWorlds2D>() {
        Some(_) => Ok(()),
        None => {
            set_last_error("PhysicsWorlds2D resource not found");
            Err(StatusCode::InternalError)
        }
    })?;
    if is_deferred() {
        overlay_update_value(
            Entity::PLACEHOLDER,
            GRAVITY_OVERLAY_KEY,
            |written: &mut WrittenGravity| {
                written.insert(id, gravity);
            },
        );
        push_world_command(move |world| apply_gravity(world, id, gravity));
        return Ok(());
    }
    write_world_status(|world| {
        apply_gravity(world, id, gravity);
        Ok(())
    })
}

fn apply_gravity(world: &mut World, id: WorldId2D, gravity: Vec2) {
    let is_default = id == WorldId2D::default();
    if is_default && let Some(settings) = world.get_resource_mut::<PhysicsSettings2D>() {
        settings.gravity = gravity;
    }
    if let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() {
        if is_default {
            worlds.default_gravity = gravity;
        }
        worlds.get_or_default(id).gravity = gravity;
    }
}
