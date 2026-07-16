use std::sync::Arc;

use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
pub(super) use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::script_commands::{is_deferred, overlay_get_tilemap_tile};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_tilemap::{canonical_tileset_handle, Tilemap, Tileset};

pub(super) fn with_tilemap(
    entity: FfiEntity,
    f: impl FnOnce(&World, acacia_core::Entity, &Tilemap) -> StatusCode,
) -> StatusCode {
    let result = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tilemap) = world.get_component::<Tilemap>(e) else {
            set_last_error("entity has no Tilemap");
            return StatusCode::ComponentNotFound;
        };
        f(world, e, tilemap)
    });
    match result {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub(super) fn loaded_tileset(world: &World, tilemap: &Tilemap) -> Result<Arc<Tileset>, StatusCode> {
    let server = world.get_resource::<AssetServer>();
    match canonical_tileset_handle(server, tilemap.tileset()).get() {
        Some(tileset) => Ok(tileset),
        None => {
            set_last_error("tileset asset is not loaded");
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) fn checked_cell(tilemap: &Tilemap, x: i32, y: i32) -> Result<(u32, u32), StatusCode> {
    let size = tilemap.size();
    let (width, height) = (size.x, size.y);
    if x < 0 || y < 0 || x as u32 >= width || y as u32 >= height {
        set_last_error(&format!(
            "tile coordinate ({x}, {y}) is outside tilemap of size ({width}, {height})"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    Ok((x as u32, y as u32))
}

pub(super) fn checked_tile_id(tileset: &Tileset, tile_id: i32) -> Result<u16, StatusCode> {
    let count = tileset.tiles.len();
    if tile_id < 0 || tile_id as usize >= count {
        set_last_error(&format!(
            "tile id {tile_id} is outside the {count}-tile tileset"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    match u16::try_from(tile_id) {
        Ok(id) => Ok(id),
        Err(_) => {
            set_last_error(&format!("tile id {tile_id} does not fit in 16 bits"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) fn observed_tile(
    e: acacia_core::Entity,
    tilemap: &Tilemap,
    x: u32,
    y: u32,
) -> Option<u16> {
    if is_deferred() {
        if let Some(pending) = overlay_get_tilemap_tile(e, x, y) {
            return pending;
        }
    }
    tilemap.get_tile(x, y)
}
