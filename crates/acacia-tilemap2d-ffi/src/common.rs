use acacia_core::{Entity, RectInt, Vector2Int};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::sync::Arc;

use crate::overlays::overlay_get_tilemap_tile;
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_component_or_report, write_world as with_world_mut};
pub(super) use acacia_scripting_core::ffi::access::{read_world as with_world, with_component_or_report};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::{TileCell2D, Tilemap2D, TilemapBoundsError2D, Tileset2D};

const MISSING: &str = "entity has no Tilemap2D";

pub(super) fn with_tilemap(
    entity: FfiEntity,
    f: impl FnOnce(&World, acacia_core::Entity, &Tilemap2D) -> StatusCode,
) -> StatusCode {
    with_component_or_report::<Tilemap2D>(entity, MISSING, f)
}

/// Run `read` on the entity's `Tilemap2D`, reporting a dead entity, a
/// missing component or no world as the last error.
pub(super) fn read_tilemap<T>(entity: FfiEntity, read: impl FnOnce(Entity, &Tilemap2D) -> T) -> Result<T, StatusCode> {
    let e = Entity::from(entity);
    read_component_or_report::<Tilemap2D, T>(e, MISSING, |tilemap| read(e, tilemap))
}

/// Apply `edit` to the entity's `Tilemap2D` now, or queue it during deferred
/// dispatch after `record` notes the pending value for the script's reads.
pub(super) fn update_tilemap(
    entity: FfiEntity,
    record: impl FnOnce(Entity),
    edit: impl FnOnce(&mut Tilemap2D) + Send + Sync + 'static,
) -> StatusCode {
    let e = Entity::from(entity);
    let write = move |world: &mut World| {
        if world.is_alive(e)
            && let Some(mut tilemap) = world.get_component_mut::<Tilemap2D>(e)
        {
            edit(&mut tilemap);
        }
    };
    if is_deferred() {
        record(e);
        push_world_command(write);
        return StatusCode::Ok;
    }
    match with_world_mut(write) {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

pub(super) fn loaded_tileset(world: &World, tilemap: &Tilemap2D) -> Result<Arc<Tileset2D>, StatusCode> {
    let server = world.get_resource::<AssetServer>();
    match AssetServer::canonical_handle(server.as_deref(), tilemap.tileset_handle()).get() {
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
pub(super) fn bounds_error_status(err: TilemapBoundsError2D) -> StatusCode {
    set_last_error(&err.to_string());
    match err {
        TilemapBoundsError2D::Overflow { .. } => StatusCode::InvalidArgument,
        TilemapBoundsError2D::Allocation { .. } => StatusCode::InternalError,
    }
}

pub(super) fn checked_tile_id(tileset: &Tileset2D, tile_id: i32) -> Result<u32, StatusCode> {
    let count = acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(tileset).len();
    if tile_id < 0 || tile_id as usize >= count {
        set_last_error(&format!("tile id {tile_id} is outside the {count}-tile tileset"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(tile_id as u32)
}

/// A real tile id with no tileset to check it against.
pub(super) fn unchecked_tile_id(tile_id: i32) -> Result<u32, StatusCode> {
    u32::try_from(tile_id).map_err(|_| {
        set_last_error(&format!("tile id {tile_id} is neither -1 nor an index"));
        StatusCode::InvalidArgument
    })
}

/// The flip bits a cell crosses the boundary with.
const FLIP_HORIZONTAL: u8 = 1;
const FLIP_VERTICAL: u8 = 1 << 1;
const FLIP_DIAGONAL: u8 = 1 << 2;
const FLIP_BITS: u8 = FLIP_HORIZONTAL | FLIP_VERTICAL | FLIP_DIAGONAL;

/// The cell `tile_id`, `flips` and `tint` name: empty for `-1`, else the id
/// `real_id` accepts with the flips and the tint palette index. Clearing
/// never calls `real_id`, so it needs no tileset. Flip bits past the three
/// flips, or flips or a tint on an empty cell, are `InvalidArgument`.
pub(super) fn cell_from(
    tile_id: i32,
    flips: u8,
    tint: u8,
    real_id: impl FnOnce(i32) -> Result<u32, StatusCode>,
) -> Result<TileCell2D, StatusCode> {
    if flips & !FLIP_BITS != 0 {
        set_last_error(&format!("flips {flips:#04x} set bits past the three flips"));
        return Err(StatusCode::InvalidArgument);
    }
    if tile_id == -1 {
        if flips != 0 {
            set_last_error("an empty cell has no flips");
            return Err(StatusCode::InvalidArgument);
        }
        if tint != 0 {
            set_last_error("an empty cell has no tint");
            return Err(StatusCode::InvalidArgument);
        }
        return Ok(TileCell2D::EMPTY);
    }
    Ok(TileCell2D::transformed(
        real_id(tile_id)?,
        flips & FLIP_HORIZONTAL != 0,
        flips & FLIP_VERTICAL != 0,
        flips & FLIP_DIAGONAL != 0,
    )
    .with_tint(tint))
}

pub(super) fn observed_tile(e: acacia_core::Entity, tilemap: &Tilemap2D, cell: Vector2Int) -> TileCell2D {
    if is_deferred()
        && let Some(pending) = overlay_get_tilemap_tile(e, cell.x, cell.y)
    {
        return pending;
    }
    tilemap.get_tile(cell)
}

/// The three outputs of a cell read: the tile id, its flip bits and its tint
/// palette index.
pub(super) struct TileOut<'a> {
    tile: Out<'a, i32>,
    flips: Out<'a, u8>,
    tint: Out<'a, u8>,
}

impl<'a> TileOut<'a> {
    /// The outputs, or `InvalidArgument` naming the first missing one.
    pub(super) fn new(tile: Out<'a, i32>, flips: Out<'a, u8>, tint: Out<'a, u8>) -> Result<Self, StatusCode> {
        let nulls = [
            (tile.is_null(), "out_tile"),
            (flips.is_null(), "out_flips"),
            (tint.is_null(), "out_tint"),
        ];
        if let Some((_, name)) = nulls.into_iter().find(|&(null, _)| null) {
            return Err(report(name, ArgError::Null { len: None }));
        }
        Ok(Self { tile, flips, tint })
    }

    /// Write `tile` as its id (`-1` for an empty cell), its flip bits and its
    /// tint palette index (both `0` for an empty cell).
    pub(super) fn write(self, tile: TileCell2D) -> StatusCode {
        self.tile
            .write(tile.tile_id().and_then(|id| i32::try_from(id).ok()).unwrap_or(-1));
        let mut flips = 0;
        for (set, bit) in [
            (tile.flip_horizontal(), FLIP_HORIZONTAL),
            (tile.flip_vertical(), FLIP_VERTICAL),
            (tile.flip_diagonal(), FLIP_DIAGONAL),
        ] {
            if set {
                flips |= bit;
            }
        }
        self.flips.write(flips);
        self.tint.write(tile.tint());
        StatusCode::Ok
    }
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
        Ok(Self { x, y, width, height })
    }

    pub(super) fn write(self, bounds: RectInt) -> StatusCode {
        self.x.write(bounds.position().x);
        self.y.write(bounds.position().y);
        self.width.write(bounds.size().x);
        self.height.write(bounds.size().y);
        StatusCode::Ok
    }
}
