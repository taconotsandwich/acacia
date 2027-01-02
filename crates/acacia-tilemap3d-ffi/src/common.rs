use acacia_tilemap3d::engine::Tilemap3DHandles;
use std::mem::MaybeUninit;
use std::sync::Arc;

use acacia_core::{BoundsInt, Vector3, Vector3Int};
use acacia_ecs::World;
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_ffi_abi::{ArgError, Out, copy_exact};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
pub(super) use acacia_scripting_core::ffi::access::{
    no_world_status, with_component_or_report, write_world as with_world_mut,
};
use acacia_scripting_core::ffi::transform3d::world::world_transform_3d;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use acacia_tilemap3d::{
    CellHit, CellOrientation, TileCell3D, TileDef3D, Tilemap3D, TilemapBoundsError3D, Tileset3D,
    loaded_tileset as loaded,
};

use crate::pending::pending_tile;

pub(super) fn with_tilemap(
    entity: FfiEntity,
    f: impl FnOnce(&World, acacia_core::Entity, &Tilemap3D) -> StatusCode,
) -> StatusCode {
    with_component_or_report::<Tilemap3D>(entity, "entity has no Tilemap3D", f)
}

/// Apply `edit` to the entity's `Tilemap3D` now, or queue it during
/// deferred dispatch. The caller validated the edit against the committed
/// component first; a queued edit whose entity or component is gone at the
/// flush is dropped.
pub(super) fn apply(
    e: acacia_core::Entity,
    edit: impl FnOnce(&mut Tilemap3D) -> StatusCode + Send + Sync + 'static,
) -> StatusCode {
    if is_deferred() {
        push_world_command(move |world| {
            if world.is_alive(e)
                && let Some(mut tilemap) = world.get_component_mut::<Tilemap3D>(e)
            {
                let _ = edit(&mut tilemap);
            }
        });
        return StatusCode::Ok;
    }
    with_world_mut(|world| match world.get_component_mut::<Tilemap3D>(e) {
        Some(mut tilemap) => edit(&mut tilemap),
        None => {
            set_last_error("entity has no Tilemap3D");
            StatusCode::ComponentNotFound
        }
    })
    .unwrap_or_else(no_world_status)
}

pub(super) fn loaded_tileset(world: &World, tilemap: &Tilemap3D) -> Result<Arc<Tileset3D>, StatusCode> {
    let server = world.get_resource::<AssetServer>();
    loaded(server.as_deref(), tilemap.tileset_handle()).ok_or_else(|| {
        set_last_error("tileset asset is not loaded");
        StatusCode::InvalidArgument
    })
}

pub(super) fn checked_tile(tileset: &Tileset3D, tile_id: i32) -> Result<&TileDef3D, StatusCode> {
    u32::try_from(tile_id)
        .ok()
        .and_then(|id| acacia_tilemap3d::engine::tileset_3d_tile(tileset, id))
        .ok_or_else(|| {
            set_last_error(&format!("tile id {tile_id} is not in the tileset"));
            StatusCode::InvalidArgument
        })
}

pub(super) fn checked_orientation(index: u8) -> Result<CellOrientation, StatusCode> {
    CellOrientation::new(index).ok_or_else(|| {
        set_last_error(&format!("orientation {index} is not below 24"));
        StatusCode::InvalidArgument
    })
}

/// The cell value `tile_id` and `orientation` name, with no tileset to
/// check the id against: empty for `-1`.
pub(super) fn unchecked_cell(tile_id: i32, orientation: u8) -> Result<TileCell3D, StatusCode> {
    let orientation = checked_orientation(orientation)?;
    match tile_id {
        -1 => Ok(TileCell3D::EMPTY),
        id if id >= 0 => Ok(TileCell3D::new(id as u32, orientation)),
        _ => {
            set_last_error(&format!("tile id {tile_id} is neither -1 nor an index"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// The cell value `tile_id` and `orientation` name, with a real id checked
/// against the tilemap's loaded tileset: empty for `-1`.
pub(super) fn tileset_cell(
    world: &World,
    tilemap: &Tilemap3D,
    tile_id: i32,
    orientation: u8,
) -> Result<TileCell3D, StatusCode> {
    let tile = unchecked_cell(tile_id, orientation)?;
    if !tile.is_empty() {
        let tileset = loaded_tileset(world, tilemap)?;
        checked_tile(&tileset, tile_id)?;
    }
    Ok(tile)
}

/// `Ok`, or the status of a cell edit the tilemap refused, with the reason
/// as the last error: bounds grown past `i32` are the caller's argument,
/// chunks that cannot be allocated are not.
pub(super) fn bounds_status(result: Result<bool, TilemapBoundsError3D>) -> StatusCode {
    match result {
        Ok(_) => StatusCode::Ok,
        Err(err) => {
            set_last_error(&err.to_string());
            match err {
                TilemapBoundsError3D::Overflow { .. } => StatusCode::InvalidArgument,
                TilemapBoundsError3D::Allocation { .. } => StatusCode::InternalError,
            }
        }
    }
}

/// The bounds at `position` with `size`, or `InvalidArgument` when a size
/// is negative or the max corner overflows `i32`.
pub(super) fn checked_bounds(position: Vector3Int, size: Vector3Int) -> Result<BoundsInt, StatusCode> {
    BoundsInt::try_new(position, size).ok_or_else(|| {
        set_last_error(&format!("bounds at {position} with size {size} are not representable"));
        StatusCode::InvalidArgument
    })
}

/// `InvalidArgument` when growing `bounds` to hold the cells from `first`
/// to `last` overflows `i32`.
pub(super) fn check_growth(bounds: BoundsInt, first: Vector3Int, last: Vector3Int) -> Result<(), StatusCode> {
    if bounds
        .encapsulate(first)
        .and_then(|grown| grown.encapsulate(last))
        .is_some()
    {
        return Ok(());
    }
    set_last_error(&format!(
        "cells {first} to {last} are too far from tilemap bounds {bounds} to grow them"
    ));
    Err(StatusCode::InvalidArgument)
}

/// The tile at `cell`, with the calling script's pending writes during
/// deferred dispatch.
pub(super) fn observed_tile(e: acacia_core::Entity, tilemap: &Tilemap3D, cell: Vector3Int) -> TileCell3D {
    if is_deferred()
        && let Some(tile) = pending_tile(e, cell)
    {
        return tile;
    }
    tilemap.get_tile(cell)
}

pub(super) fn global_transform(world: &World, e: acacia_core::Entity) -> Result<WorldTransform3D, StatusCode> {
    world_transform_3d(world, e).ok_or_else(|| {
        set_last_error("entity has no WorldTransform3D");
        StatusCode::MissingRequiredComponent
    })
}

pub(super) fn ffi_vec3(v: Vector3) -> FfiVec3 {
    FfiVec3 { x: v.x, y: v.y, z: v.z }
}

/// `v` as a `Vector3`, or `InvalidArgument` naming `what` when it is not
/// finite.
pub(super) fn finite(v: FfiVec3, what: &str) -> Result<Vector3, StatusCode> {
    let v = Vector3::new(v.x, v.y, v.z);
    if v.is_finite() {
        return Ok(v);
    }
    set_last_error(&format!("{what} {v} is not finite"));
    Err(StatusCode::InvalidArgument)
}

/// The tile id crossing the boundary: `-1` for an empty cell.
pub(super) fn tile_id_out(tile: TileCell3D) -> i32 {
    tile.tile_id().and_then(|id| i32::try_from(id).ok()).unwrap_or(-1)
}

/// Write a cell value as its tile id (`-1` empty) and orientation index.
pub(super) fn write_tile(tile: TileCell3D, out_tile: Out<'_, i32>, out_orientation: Out<'_, u8>) {
    out_tile.write(tile_id_out(tile));
    out_orientation.write(tile.orientation().index());
}

/// `bounds` as six `i32`s: its min cell, then its size.
pub(super) fn bounds_out(bounds: BoundsInt) -> [i32; 6] {
    let (min, size) = (bounds.position(), bounds.size());
    [min.x, min.y, min.z, size.x, size.y, size.z]
}

/// Write the cell count to `out_count` and, when `out_cells` holds them
/// all, the cells as `x, y, z` triples, so callers probe with an empty
/// buffer and retry.
pub(super) fn write_cells(
    cells: impl Iterator<Item = Vector3Int>,
    out_cells: &mut [MaybeUninit<[i32; 3]>],
    out_count: Out<'_, i32>,
) -> StatusCode {
    let cells: Vec<[i32; 3]> = cells.map(<[i32; 3]>::from).collect();
    let Ok(count) = i32::try_from(cells.len()) else {
        set_last_error(&format!("{} cells are more than an i32 count holds", cells.len()));
        return StatusCode::InvalidArgument;
    };
    out_count.write(count);
    let _ = copy_exact(out_cells, &cells);
    StatusCode::Ok
}

/// The outputs of a raycast: the hit cell and face normal, the distance,
/// the cell value, and whether anything was hit.
pub(super) struct HitOutputs<'a> {
    cell: Out<'a, [i32; 3]>,
    normal: Out<'a, [i32; 3]>,
    distance: Out<'a, f32>,
    tile: Out<'a, i32>,
    orientation: Out<'a, u8>,
    found: Out<'a, u8>,
}

impl<'a> HitOutputs<'a> {
    /// The outputs, or `InvalidArgument` naming the first missing one.
    pub(super) fn new(
        cell: Out<'a, [i32; 3]>,
        normal: Out<'a, [i32; 3]>,
        distance: Out<'a, f32>,
        tile: Out<'a, i32>,
        orientation: Out<'a, u8>,
        found: Out<'a, u8>,
    ) -> Result<Self, StatusCode> {
        let nulls = [
            (cell.is_null(), "out_cell"),
            (normal.is_null(), "out_normal"),
            (distance.is_null(), "out_distance"),
            (tile.is_null(), "out_tile"),
            (orientation.is_null(), "out_orientation"),
            (found.is_null(), "out_found"),
        ];
        if let Some((_, name)) = nulls.into_iter().find(|&(null, _)| null) {
            return Err(report(name, ArgError::Null { len: None }));
        }
        Ok(Self {
            cell,
            normal,
            distance,
            tile,
            orientation,
            found,
        })
    }

    /// Write `hit`; a miss writes `found = 0` only.
    pub(super) fn write(self, hit: Option<CellHit>) -> StatusCode {
        self.found.write(u8::from(hit.is_some()));
        if let Some(hit) = hit {
            self.cell.write(hit.cell.to_array());
            self.normal.write(hit.normal.to_array());
            self.distance.write(hit.distance);
            write_tile(hit.value, self.tile, self.orientation);
        }
        StatusCode::Ok
    }
}
