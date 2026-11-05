use super::types::{vec2_from_ffi_checked, vec2_to_ffi};
use crate::{PhysicsConfig2D, PhysicsWorlds2D, WorldId2D};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiVec2, StatusCode};

/// Read the current gravity vector for `world_id`.
///
/// # Safety
///
/// `out_gravity` must point to a valid, writable `FfiVec2`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_2d_get_gravity(
    world_id: u32,
    out_gravity: *mut FfiVec2,
) -> StatusCode {
    if out_gravity.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let id = WorldId2D(world_id);
        if let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() {
            if let Some(pw) = worlds.get(id) {
                unsafe { *out_gravity = vec2_to_ffi(pw.gravity) };
                return StatusCode::Ok;
            }
        }
        // Fall back to `PhysicsConfig2D.gravity` for world 0 if no world
        // exists yet.
        if world_id == 0 {
            if let Some(cfg) = world.get_resource::<PhysicsConfig2D>() {
                unsafe { *out_gravity = vec2_to_ffi(cfg.gravity) };
                return StatusCode::Ok;
            }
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
}

/// Set the gravity vector for `world_id`. When `world_id == 0`, also updates
/// `PhysicsConfig2D.gravity` so future worlds inherit the new value.
///
/// # Safety
///
/// `gravity` must point to a valid, readable `FfiVec2`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_physics_2d_set_gravity(
    world_id: u32,
    gravity: *const FfiVec2,
) -> StatusCode {
    if gravity.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let g = unsafe { *gravity };
    let new_gravity = match vec2_from_ffi_checked(g, "2D gravity") {
        Ok(value) => value,
        Err(status) => return status,
    };
    match with_world_mut(|world| {
        if world_id == 0 {
            if let Some(cfg) = world.get_resource_mut::<PhysicsConfig2D>() {
                cfg.gravity = new_gravity;
            }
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
}
