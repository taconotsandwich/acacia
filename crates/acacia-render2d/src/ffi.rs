//! FFI exports for the `SpriteRenderer` 2D component.
//!
//! Scripts use `acacia_render2d_sprite_renderer_set_sprite` to swap the
//! displayed sprite each frame (the typical animation-driven path), and the
//! flag entry points to drive flip, visibility and sort order. The sprite
//! setter routes through the world's [`AssetServer`] so the component's
//! `Handle<Sprite>` is tracked by the asset server's reference graph, the same
//! way other handle-resolving FFIs work. Every setter defers during script
//! dispatch through
//! [`push_world_command`](acacia_scripting_core::script_commands::push_world_command),
//! recording the pending value in the sprite-renderer overlay so a script reads
//! back its own writes before they land.
//!
//! This crate owns the sprite renderer domain's `#[unsafe(no_mangle)] extern "C"`
//! exports. The handle, color, fill and lifecycle descriptors live beside them
//! in `api/sprite_renderer.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`; the eight flag entry points are declared in the central
//! `manual_web.toml`, the cross-domain catalog of `skip_csharp` declarations,
//! and stay there. The table below is the crate's side of the
//! [`acacia_scripting_core::domain_ffi`] contract: `tests/integration/ffi.rs`
//! asserts it names every export this crate declares.

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, StatusCode};

use crate::SpriteRenderer;
use crate::sprite_asset::Sprite;

pub(super) const FFI_ERROR_BOOL: FfiBool = FfiBool(u8::MAX);
pub(super) const FFI_ERROR_I32: i32 = i32::MIN;

pub(super) unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null sprite id pointer");
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    Some(AssetId::from_uuid(uuid::Uuid::from_bytes(
        bytes.try_into().unwrap(),
    )))
}

pub(super) fn bool_from_ffi(value: FfiBool, name: &str) -> Result<bool, StatusCode> {
    match value.0 {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) unsafe fn copy_uuid_bytes(uuid_bytes: &[u8; 16], out_ptr: *mut u8) {
    unsafe {
        std::ptr::copy_nonoverlapping(uuid_bytes.as_ptr(), out_ptr, 16);
    }
}

fn sprite_handle(world: &acacia_ecs::World, id: AssetId) -> acacia_loader::Handle<Sprite> {
    match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<Sprite>(id),
        None => acacia_loader::Handle::<Sprite>::new(id),
    }
}

pub(super) fn write_sprite_renderer_sprite(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    sprite: AssetId,
) {
    let handle = sprite_handle(world, sprite);
    if let Some(renderer) = world.get_component_mut::<SpriteRenderer>(entity) {
        renderer.sprite = handle;
    }
}

mod color;
mod lifecycle;
mod properties;
mod sprite;
mod state;

pub use lifecycle::{acacia_render2d_sprite_renderer_add, acacia_render2d_sprite_renderer_remove};
use state::{read_sprite_renderer, update_sprite_renderer};

pub use color::{
    acacia_render2d_sprite_renderer_get_color, acacia_render2d_sprite_renderer_get_fill,
    acacia_render2d_sprite_renderer_set_color, acacia_render2d_sprite_renderer_set_fill,
};
pub use properties::{
    acacia_render2d_sprite_renderer_get_flip_x, acacia_render2d_sprite_renderer_get_flip_y,
    acacia_render2d_sprite_renderer_get_sorting_order, acacia_render2d_sprite_renderer_get_visible,
    acacia_render2d_sprite_renderer_set_flip_x, acacia_render2d_sprite_renderer_set_flip_y,
    acacia_render2d_sprite_renderer_set_sorting_order, acacia_render2d_sprite_renderer_set_visible,
};
pub use sprite::{
    acacia_render2d_sprite_renderer_get_sprite, acacia_render2d_sprite_renderer_set_sprite,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "render2d",
    exports: [
        acacia_render2d_sprite_renderer_add,
        acacia_render2d_sprite_renderer_remove,
        acacia_render2d_sprite_renderer_get_color,
        acacia_render2d_sprite_renderer_get_fill,
        acacia_render2d_sprite_renderer_get_flip_x,
        acacia_render2d_sprite_renderer_get_flip_y,
        acacia_render2d_sprite_renderer_get_sorting_order,
        acacia_render2d_sprite_renderer_get_sprite,
        acacia_render2d_sprite_renderer_get_visible,
        acacia_render2d_sprite_renderer_set_flip_x,
        acacia_render2d_sprite_renderer_set_color,
        acacia_render2d_sprite_renderer_set_fill,
        acacia_render2d_sprite_renderer_set_flip_y,
        acacia_render2d_sprite_renderer_set_sorting_order,
        acacia_render2d_sprite_renderer_set_sprite,
        acacia_render2d_sprite_renderer_set_visible,
    ],
}
