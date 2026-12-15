use acacia_physics2d::{PhysicsConfig2D, PhysicsWorlds2D, WorldId2D};
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::validation::require_finite_vec2;
use acacia_scripting_core::{FfiVec2, StatusCode, report};
use glam::Vec2;

/// Read the current gravity vector for `world_id`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_get_gravity(world_id: u32, out_gravity: Out<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_gravity.is_null() {
            return report("out_gravity", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let id = WorldId2D(world_id);
            if let Some(worlds) = world.get_resource::<PhysicsWorlds2D>()
                && let Some(pw) = worlds.get(id)
            {
                out_gravity.write(FfiVec2::from(pw.gravity));
                return StatusCode::Ok;
            }
            // Fall back to `PhysicsConfig2D.gravity` for world 0 if no world
            // exists yet.
            if world_id == 0
                && let Some(cfg) = world.get_resource::<PhysicsConfig2D>()
            {
                out_gravity.write(FfiVec2::from(cfg.gravity));
                return StatusCode::Ok;
            }
            set_last_error("physics world not initialized for the given world id");
            StatusCode::ComponentNotFound
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Set the gravity vector for `world_id`. When `world_id == 0`, also updates
/// `PhysicsConfig2D.gravity` so future worlds inherit the new value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_physics2d_set_gravity(world_id: u32, gravity: In<'_, FfiVec2>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let gravity = match required(gravity) {
            Ok(gravity) => gravity,
            Err(err) => return report("gravity", err),
        };
        let g = *gravity;
        let new_gravity = match require_finite_vec2(Vec2::from(g), "2D gravity") {
            Ok(value) => value,
            Err(status) => return status,
        };
        match with_world_mut(|world| {
            if world_id == 0
                && let Some(cfg) = world.get_resource_mut::<PhysicsConfig2D>()
            {
                cfg.gravity = new_gravity;
            }
            let id = WorldId2D(world_id);
            let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() else {
                set_last_error("PhysicsWorlds2D resource not found");
                return StatusCode::InternalError;
            };
            if world_id == 0 {
                // Keep the registry-level default in sync with config.
                worlds.default_gravity = new_gravity;
            }
            // Create the world lazily so the call always succeeds for valid IDs.
            let pw = worlds.get_or_default(id);
            pw.gravity = new_gravity;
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
