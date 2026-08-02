//! The `Layers2D` component accessors, the collision-matrix switches and the
//! per-world gravity get/set.

use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};

use crate::components::World2DId;
use crate::layers::{CollisionMatrix2D, Layers2D};
use crate::resources::{Physics2DConfig, PhysicsWorlds2D};

use super::types::{vec2_from_ffi_checked, vec2_to_ffi, FfiLayers2D, LAYERS_2D_KEY};

// ---------------------------------------------------------------------------
// Layers2D + CollisionMatrix2D
// ---------------------------------------------------------------------------

/// Read the entity's `Layers2D` component.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiLayers2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_layers_2d(
    entity: FfiEntity,
    out: *mut FfiLayers2D,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(layers) = script_commands::overlay_get_value(e, LAYERS_2D_KEY) {
            unsafe { *out = layers };
            return StatusCode::Ok;
        }
        match world.get_component::<Layers2D>(e) {
            Some(layers) => {
                unsafe { *out = FfiLayers2D { bits: layers.bits } };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Layers2D");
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
}

/// Write the entity's `Layers2D` component.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiLayers2D`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_layers_2d(
    entity: FfiEntity,
    data: *const FfiLayers2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, LAYERS_2D_KEY, ffi);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, Layers2D::from_bits(ffi.bits));
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, Layers2D::from_bits(ffi.bits));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn layer_bounds_ok(a: u8, b: u8) -> bool {
    a < 32 && b < 32
}

/// Read whether layers `a` and `b` collide (writes 0 or 1 to `out`).
///
/// # Safety
///
/// `out` must point to a valid, writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_collision_matrix_2d_get(
    layer_a: u8,
    layer_b: u8,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if !layer_bounds_ok(layer_a, layer_b) {
        set_last_error("layer index out of range (must be < 32)");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let value = world
            .get_resource::<CollisionMatrix2D>()
            .map(|m| u8::from(m.can_collide(layer_a, layer_b)))
            .unwrap_or(1);
        unsafe { *out = value };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Enable or disable a layer pair according to `can_collide` (non-zero = enable).
#[no_mangle]
pub extern "C" fn acacia_collision_matrix_2d_set(
    layer_a: u8,
    layer_b: u8,
    can_collide: u8,
) -> StatusCode {
    if !layer_bounds_ok(layer_a, layer_b) {
        set_last_error("layer index out of range (must be < 32)");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let Some(matrix) = world.get_resource_mut::<CollisionMatrix2D>() else {
            set_last_error("CollisionMatrix2D resource not found");
            return StatusCode::InternalError;
        };
        if can_collide != 0 {
            matrix.enable(layer_a, layer_b);
        } else {
            matrix.disable(layer_a, layer_b);
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_collision_matrix_2d_enable(layer_a: u8, layer_b: u8) -> StatusCode {
    acacia_collision_matrix_2d_set(layer_a, layer_b, 1)
}

#[no_mangle]
pub extern "C" fn acacia_collision_matrix_2d_disable(layer_a: u8, layer_b: u8) -> StatusCode {
    acacia_collision_matrix_2d_set(layer_a, layer_b, 0)
}

// ---------------------------------------------------------------------------
// Gravity get / set
// ---------------------------------------------------------------------------

/// Read the current gravity vector for `world_id`.
///
/// # Safety
///
/// `out_gravity` must point to a valid, writable `FfiVec2`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_physics_2d_get_gravity(
    world_id: u32,
    out_gravity: *mut FfiVec2,
) -> StatusCode {
    if out_gravity.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let id = World2DId(world_id);
        if let Some(worlds) = world.get_resource::<PhysicsWorlds2D>() {
            if let Some(pw) = worlds.get(id) {
                unsafe { *out_gravity = vec2_to_ffi(pw.gravity) };
                return StatusCode::Ok;
            }
        }
        // Fall back to `Physics2DConfig.gravity` for world 0 if no world
        // exists yet.
        if world_id == 0 {
            if let Some(cfg) = world.get_resource::<Physics2DConfig>() {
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
/// `Physics2DConfig.gravity` so future worlds inherit the new value.
///
/// # Safety
///
/// `gravity` must point to a valid, readable `FfiVec2`. Must not be null.
#[no_mangle]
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
            if let Some(cfg) = world.get_resource_mut::<Physics2DConfig>() {
                cfg.gravity = new_gravity;
            }
        }
        let id = World2DId(world_id);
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
