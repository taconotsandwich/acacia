use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::push_world_command;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::SpriteRenderer2D;

use super::{asset_id_from_ptr, copy_uuid_bytes, write_sprite_renderer_sprite};

/// Replace the `Sprite` handle on an entity's `SpriteRenderer2D` component.
///
/// The sprite id is resolved through the world's
/// [`AssetServer`](acacia_loader::AssetServer) so the new
/// handle is tracked by the same reference graph as everything else loaded
/// through the catalog.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer2d_set_sprite(
    entity: FfiEntity,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_sprite_renderer_sprite(e, id);
        push_world_command(move |world| {
            if world.is_alive(e) {
                write_sprite_renderer_sprite(world, e, id);
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if world.get_component::<SpriteRenderer2D>(e).is_none() {
            set_last_error("entity has no SpriteRenderer2D");
            return StatusCode::ComponentNotFound;
        }

        write_sprite_renderer_sprite(world, e, id);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Copy the current `Sprite` asset id off the renderer into a 16-byte UUID
/// buffer.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer2d_get_sprite(
    entity: FfiEntity,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null sprite id output");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return StatusCode::ComponentNotFound;
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e)
            {
                if let Some(sprite) = pending.sprite {
                    unsafe {
                        copy_uuid_bytes(sprite.uuid().as_bytes(), out_asset_id_ptr);
                    }
                    return StatusCode::Ok;
                }
            }
        }
        unsafe {
            copy_uuid_bytes(renderer.sprite.id().uuid().as_bytes(), out_asset_id_ptr);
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
