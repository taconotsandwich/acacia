//! FFI exports for the `SpriteRenderer` 2D component.
//!
//! Scripts use `acacia_sprite_renderer_set_sprite` to swap the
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
//! All descriptors for `SpriteRenderer` live in this crate's
//! `api/sprite_renderer.toml`, registered with acacia-bindgen through
//! `API_SOURCE_DIRS`. The crate's domain FFI table names every export here.

use acacia_core::AssetId;
use acacia_ffi_abi::{IdIn, required};
use acacia_loader::AssetServer;
use acacia_render::material::MaterialInstance;
use acacia_render2d::SpriteRenderer;
use acacia_render2d::sprite_asset::Sprite;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::{FfiBool, StatusCode};

pub(super) const FFI_ERROR_BOOL: FfiBool = FfiBool(u8::MAX);

/// The sprite id a script passed as `asset_id_ptr`: present and not nil.
pub(crate) fn sprite_id(asset_id_ptr: IdIn<'_>) -> Result<AssetId, StatusCode> {
    let bytes = required(asset_id_ptr).map_err(|err| report("asset_id_ptr", err))?;
    let id = AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes));
    if id.value().is_nil() {
        set_last_error("sprite id must not be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(id)
}

pub(crate) fn bool_from_ffi(value: FfiBool, name: &str) -> Result<bool, StatusCode> {
    match value.0 {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(crate) fn sprite_handle(world: &acacia_ecs::World, id: AssetId) -> acacia_loader::Handle<Sprite> {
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
    if let Some(mut renderer) = world.get_component_mut::<SpriteRenderer>(entity) {
        acacia_render2d::engine::sprite_renderer_set_handle(&mut renderer, handle);
    }
}

pub(crate) fn material_handle(world: &acacia_ecs::World, id: AssetId) -> acacia_loader::Handle<MaterialInstance> {
    match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<MaterialInstance>(id),
        None => acacia_loader::Handle::<MaterialInstance>::new(id),
    }
}

pub(super) fn write_sprite_renderer_material(
    world: &mut acacia_ecs::World,
    entity: acacia_core::Entity,
    material: Option<AssetId>,
) {
    let handle = material.map(|id| material_handle(world, id));
    if let Some(mut renderer) = world.get_component_mut::<SpriteRenderer>(entity) {
        acacia_render2d::engine::apply_set_material(&mut renderer, handle);
    }
}

mod color;
mod properties;
mod sprite;
mod state;

use state::{read_sprite_renderer, update_sprite_renderer};

pub use color::{
    acacia_sprite_renderer_get_color, acacia_sprite_renderer_get_fill, acacia_sprite_renderer_set_color,
    acacia_sprite_renderer_set_fill,
};
pub use properties::{
    acacia_sprite_renderer_get_draw_mode, acacia_sprite_renderer_get_filter_mode, acacia_sprite_renderer_get_flip_x,
    acacia_sprite_renderer_get_flip_y, acacia_sprite_renderer_get_mask_interaction,
    acacia_sprite_renderer_get_pivot_mode, acacia_sprite_renderer_get_size, acacia_sprite_renderer_get_sort_layer,
    acacia_sprite_renderer_get_sort_order, acacia_sprite_renderer_get_visible, acacia_sprite_renderer_last_error,
    acacia_sprite_renderer_set_draw_mode, acacia_sprite_renderer_set_filter_mode, acacia_sprite_renderer_set_flip_x,
    acacia_sprite_renderer_set_flip_y, acacia_sprite_renderer_set_mask_interaction,
    acacia_sprite_renderer_set_pivot_mode, acacia_sprite_renderer_set_size, acacia_sprite_renderer_set_sort_layer,
    acacia_sprite_renderer_set_sort_order, acacia_sprite_renderer_set_visible,
};
pub use sprite::{
    acacia_sprite_renderer_get_material, acacia_sprite_renderer_get_sprite, acacia_sprite_renderer_set_material,
    acacia_sprite_renderer_set_sprite,
};
