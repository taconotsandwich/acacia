use std::sync::Arc;

use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
pub(super) use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::script_commands::{is_deferred, overlay_get_tilemap_tile};
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::IVec2;

use crate::{TileCell, Tilemap2D, TilemapBoundsError, Tileset, canonical_tileset_handle};

pub(super) fn with_tilemap(
    entity: FfiEntity,
    f: impl FnOnce(&World, acacia_core::Entity, &Tilemap2D) -> StatusCode,
) -> StatusCode {
    let result = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tilemap) = world.get_component::<Tilemap2D>(e) else {
            set_last_error("entity has no Tilemap2D");
            return StatusCode::ComponentNotFound;
        };
        f(world, e, &tilemap)
    });
    match result {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub(super) fn loaded_tileset(
    world: &World,
    tilemap: &Tilemap2D,
) -> Result<Arc<Tileset>, StatusCode> {
    let server = world.get_resource::<AssetServer>();
    match canonical_tileset_handle(server.as_deref(), tilemap.tileset()).get() {
        Some(tileset) => Ok(tileset),
        None => {
            set_last_error("tileset asset is not loaded");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// Status for a bounds change the tilemap refused, with the reason as the
/// last error: a cell or bounds too far out is the caller's argument, cells
/// that cannot be allocated are not.
pub(super) fn bounds_error_status(err: TilemapBoundsError) -> StatusCode {
    set_last_error(&err.to_string());
    match err {
        TilemapBoundsError::Overflow { .. } => StatusCode::InvalidArgument,
        TilemapBoundsError::Allocation { .. } => StatusCode::InternalError,
    }
}

pub(super) fn checked_tile_id(tileset: &Tileset, tile_id: i32) -> Result<u32, StatusCode> {
    let count = tileset.tiles.len();
    if tile_id < 0 || tile_id as usize >= count {
        set_last_error(&format!(
            "tile id {tile_id} is outside the {count}-tile tileset"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(tile_id as u32)
}

pub(super) fn observed_tile(e: acacia_core::Entity, tilemap: &Tilemap2D, cell: IVec2) -> TileCell {
    if is_deferred() {
        if let Some(pending) = overlay_get_tilemap_tile(e, cell.x, cell.y) {
            return pending.map_or(TileCell::EMPTY, TileCell::new);
        }
    }
    tilemap.get_tile(cell)
}
