use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_record_sprite_renderer_add, overlay_record_sprite_renderer_remove,
    push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{asset_id_from_ptr, read_sprite_renderer, sprite_handle};
use crate::SpriteRenderer;

/// Add a sprite renderer to a live entity. Deferred creation is immediately visible to this script.
///
/// # Safety
/// `asset_id_ptr` must point to 16 readable UUID bytes in RFC 4122 order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_add(
    entity: FfiEntity,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(sprite) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };
    if sprite.uuid().is_nil() {
        set_last_error("sprite id must not be empty");
        return StatusCode::InvalidArgument;
    }
    match read_sprite_renderer(entity) {
        Ok(_) => {
            set_last_error("entity already has a SpriteRenderer");
            return StatusCode::AlreadyExists;
        }
        Err(StatusCode::ComponentNotFound) => {}
        Err(status) => return status,
    }
    let e = acacia_core::Entity::from(entity);
    let add = move |world: &mut acacia_ecs::World| {
        if world.is_alive(e) && world.get_component::<SpriteRenderer>(e).is_none() {
            let renderer = SpriteRenderer::new(sprite_handle(world, sprite));
            world.add_component(e, renderer);
        }
    };
    if is_deferred() {
        overlay_record_sprite_renderer_add(e, sprite);
        push_world_command(add);
    } else {
        write_world(add);
    }
    StatusCode::Ok
}

/// Remove only the sprite renderer. Deferred removal is immediately visible to this script.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render2d_sprite_renderer_remove(entity: FfiEntity) -> StatusCode {
    if let Err(status) = read_sprite_renderer(entity) {
        return status;
    }
    let e = acacia_core::Entity::from(entity);
    let remove = move |world: &mut acacia_ecs::World| {
        world.remove_component::<SpriteRenderer>(e);
    };
    if is_deferred() {
        overlay_record_sprite_renderer_remove(e);
        push_world_command(remove);
    } else {
        write_world(remove);
    }
    StatusCode::Ok
}
