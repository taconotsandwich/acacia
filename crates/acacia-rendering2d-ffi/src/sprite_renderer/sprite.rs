use crate::overlays::overlay_record_sprite_renderer_sprite;
use acacia_ffi_abi::{ArgError, IdIn, IdOut};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::state::clear_last_sprite_renderer_error;
use super::{read_sprite_renderer, sprite_id, write_sprite_renderer_sprite};

/// Replace the sprite handle, resolving it through the world's AssetServer.
///
/// `asset_id_ptr` holds the UUID bytes in RFC 4122 byte order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_sprite(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_renderer_error();
        let id = match sprite_id(asset_id_ptr) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if let Err(status) = read_sprite_renderer(entity) {
            return status;
        }
        let e = acacia_core::Entity::from(entity);
        let write = move |world: &mut acacia_ecs::World| {
            if world.is_alive(e) {
                write_sprite_renderer_sprite(world, e, id);
            }
        };
        if is_deferred() {
            overlay_record_sprite_renderer_sprite(e, id);
            push_world_command(write);
        } else {
            write_world(write);
        }
        StatusCode::Ok
    })
}

/// Read the sprite ID, including writes and component creation pending in this script.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_sprite(entity: FfiEntity, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        let out = out_asset_id_ptr;
        match read_sprite_renderer(entity) {
            Ok(renderer) => {
                out.write(*renderer.sprite().id().value().as_bytes());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
