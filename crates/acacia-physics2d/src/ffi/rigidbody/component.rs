use acacia_core::Entity;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{rigidbody_from_overlay, rigidbody_to_overlay};
use crate::Rigidbody2D;
use crate::ffi::types::{FfiRigidbody2D, rigidbody_from_ffi, rigidbody_to_ffi};
use crate::resources::PhysicsWorlds2D;

/// Copy the entity's `Rigidbody2D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiRigidbody2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody2d_get(
    entity: FfiEntity,
    out: *mut FfiRigidbody2D,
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
        match world.get_component::<Rigidbody2D>(e) {
            Some(rb) => {
                let ffi_rb = if acacia_scripting_core::script_commands::is_deferred() {
                    acacia_scripting_core::script_commands::overlay_get_rigidbody_2d(e)
                        .map(rigidbody_from_overlay)
                        .unwrap_or_else(|| rigidbody_to_ffi(*rb))
                } else {
                    rigidbody_to_ffi(*rb)
                };
                unsafe { *out = ffi_rb };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no Rigidbody2D");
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

/// Overwrite `entity`'s `Rigidbody2D`, dropping its live body first when the
/// new value moves it to another physics world or changes its body type — the
/// backend rebuilds the body from the new component on the next sync.
fn replace_rigidbody(world: &mut acacia_ecs::World, e: Entity, new_rb: Rigidbody2D) {
    let prev_meta = world
        .get_component::<Rigidbody2D>(e)
        .map(|prev| (prev.world, prev.body_type));
    let needs_rebuild = prev_meta
        .map(|(prev_world, prev_body_type)| {
            prev_world != new_rb.world || prev_body_type != new_rb.body_type
        })
        .unwrap_or(false);
    if needs_rebuild {
        let prev_world = prev_meta.map(|(w, _)| w).unwrap_or_default();
        if let Some(worlds) = world.get_resource_mut::<PhysicsWorlds2D>() {
            if let Some(pw) = worlds.get_mut(prev_world) {
                if pw.has_body(e) {
                    pw.remove_body(e);
                }
            }
        }
    }
    world.add_component(e, new_rb);
}

/// Write the entity's `Rigidbody2D`. Adds the component if missing.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiRigidbody2D`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_rigidbody2d_set(
    entity: FfiEntity,
    data: *const FfiRigidbody2D,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }
    let ffi = unsafe { *data };
    let new_rb = match rigidbody_from_ffi(ffi) {
        Ok(rb) => rb,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_rigidbody_2d(
            e,
            rigidbody_to_overlay(ffi),
        );
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if world.is_alive(e) {
                replace_rigidbody(world, e, new_rb);
            }
        });
        return StatusCode::Ok;
    }
    match with_world_mut(|world| {
        let e = Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        replace_rigidbody(world, e, new_rb);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
