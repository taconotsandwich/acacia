use std::sync::Arc;

use crate::overlays::overlay_get_tilemap_tile;
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
pub(super) use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::{
    RectInt, TileCell, Tilemap2D, TilemapBoundsError, Tileset, canonical_tileset_handle,
};
use glam::IVec2;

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
    if is_deferred()
        && let Some(pending) = overlay_get_tilemap_tile(e, cell.x, cell.y)
    {
        return pending.map_or(TileCell::EMPTY, TileCell::new);
    }
    tilemap.get_tile(cell)
}

/// The tile id crossing the boundary: `-1` for an empty cell.
pub(super) fn tile_id_out(tile: TileCell) -> i32 {
    tile.tile_id()
        .and_then(|id| i32::try_from(id).ok())
        .unwrap_or(-1)
}

/// The four outputs of a bounds read: the min cell, then the size.
pub(super) struct BoundsOut<'a> {
    x: Out<'a, i32>,
    y: Out<'a, i32>,
    width: Out<'a, i32>,
    height: Out<'a, i32>,
}

impl<'a> BoundsOut<'a> {
    /// The outputs, or `InvalidArgument` naming the first missing one.
    pub(super) fn new(
        x: Out<'a, i32>,
        y: Out<'a, i32>,
        width: Out<'a, i32>,
        height: Out<'a, i32>,
    ) -> Result<Self, StatusCode> {
        let nulls = [
            (x.is_null(), "out_x"),
            (y.is_null(), "out_y"),
            (width.is_null(), "out_width"),
            (height.is_null(), "out_height"),
        ];
        if let Some((_, name)) = nulls.into_iter().find(|&(null, _)| null) {
            return Err(report(name, ArgError::Null { len: None }));
        }
        Ok(Self {
            x,
            y,
            width,
            height,
        })
    }

    pub(super) fn write(self, bounds: RectInt) -> StatusCode {
        self.x.write(bounds.position().x);
        self.y.write(bounds.position().y);
        self.width.write(bounds.size().x);
        self.height.write(bounds.size().y);
        StatusCode::Ok
    }
}
