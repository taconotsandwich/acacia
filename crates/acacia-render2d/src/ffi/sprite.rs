use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_record_sprite_renderer_sprite, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{
    asset_id_from_ptr, copy_uuid_bytes, read_sprite_renderer, write_sprite_renderer_sprite,
};

/// Replace the sprite handle, resolving it through the world's AssetServer.
///
/// # Safety
/// `asset_id_ptr` must point to 16 readable UUID bytes in RFC 4122 byte order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_set_sprite(
    entity: FfiEntity,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };
    if id.uuid().is_nil() {
        set_last_error("sprite id must not be empty");
        return StatusCode::InvalidArgument;
    }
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
}

/// Read the sprite ID, including writes and component creation pending in this script.
///
/// # Safety
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_get_sprite(
    entity: FfiEntity,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null sprite id output");
        return StatusCode::InvalidArgument;
    }
    match read_sprite_renderer(entity) {
        Ok(renderer) => {
            unsafe {
                copy_uuid_bytes(renderer.sprite.id().uuid().as_bytes(), out_asset_id_ptr);
            }
            StatusCode::Ok
        }
        Err(status) => status,
    }
}
