use acacia_physics3d::ColliderProps3D;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::helpers::{COLLIDER_PROPS_KEY, collider_props_from_ffi};
use crate::ffi_types::FfiColliderProps;

/// Copy the entity's `ColliderProps3D` into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider_props3d_get(entity: FfiEntity, out: Out<'_, FfiColliderProps>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if let Some(props) = script_commands::overlay_get_value(e, COLLIDER_PROPS_KEY) {
                out.write(props);
                return StatusCode::Ok;
            }
            match world.get_component::<ColliderProps3D>(e) {
                Some(props) => {
                    out.write(FfiColliderProps::from(*props));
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
    })
}

/// Overwrite the entity's `ColliderProps3D` with the value at `data`.
/// If the entity does not have `ColliderProps3D`, one is added.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collider_props3d_set(entity: FfiEntity, data: In<'_, FfiColliderProps>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let data = match required(data) {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        let ffi_props = *data;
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
                        world.add_component(e, props);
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
    })
}
