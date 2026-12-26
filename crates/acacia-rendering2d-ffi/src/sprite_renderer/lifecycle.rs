use crate::overlays::{overlay_record_sprite_renderer_add, overlay_record_sprite_renderer_remove};
use acacia_ffi_abi::IdIn;
use acacia_render2d::SpriteRenderer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::state::clear_last_sprite_renderer_error;
use super::{read_sprite_renderer, sprite_handle, sprite_id};

/// Add a sprite renderer to a live entity. Deferred creation is immediately visible to this script.
///
/// `asset_id_ptr` holds the UUID bytes in RFC 4122 order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_add(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_renderer_error();
        let sprite = match sprite_id(asset_id_ptr) {
            Ok(sprite) => sprite,
            Err(status) => return status,
        };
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
    })
}

/// Remove only the sprite renderer. Deferred removal is immediately visible to this script.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_remove(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_renderer_error();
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
    })
}
