use crate::ColliderProps3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::helpers::{collider_props_from_ffi, COLLIDER_PROPS_KEY};
use super::types::FfiColliderProps;

/// Copy the entity's `ColliderProps3D` into `out`.
///
/// # Safety
///
/// `out` must point to a valid, writable `FfiColliderProps`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider_props_get(
    entity: FfiEntity,
    out: *mut FfiColliderProps,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(props) = script_commands::overlay_get_value(e, COLLIDER_PROPS_KEY) {
            unsafe { *out = props };
            return StatusCode::Ok;
        }
        match world.get_component::<ColliderProps3D>(e) {
            Some(props) => {
                unsafe { *out = FfiColliderProps::from(props.clone()) };
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no ColliderProps");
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

/// Overwrite the entity's `ColliderProps3D` with the value at `data`.
/// If the entity does not have `ColliderProps3D`, one is added.
///
/// # Safety
///
/// `data` must point to a valid, readable `FfiColliderProps`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collider_props_set(
    entity: FfiEntity,
    data: *const FfiColliderProps,
) -> StatusCode {
    if data.is_null() {
        set_last_error("null input pointer");
        return StatusCode::InvalidArgument;
    }

    let ffi_props = unsafe { *data };
    let props = match collider_props_from_ffi(ffi_props) {
        Ok(props) => props,
        Err(status) => return status,
    };
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            script_commands::overlay_record_value(e, COLLIDER_PROPS_KEY, ffi_props);
            script_commands::push_world_command(move |world| {
                if world.is_alive(e) {
                    world.add_component(e, props.clone());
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
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, props);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
