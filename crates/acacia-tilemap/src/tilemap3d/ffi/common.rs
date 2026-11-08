use std::mem::MaybeUninit;
use std::sync::Arc;

use acacia_ecs::World;
use acacia_ecs::transform3d::GlobalTransform3D;
use acacia_loader::AssetServer;
use acacia_scripting_core::abi::{Out, copy_exact, required};
use acacia_scripting_core::error_buffer::set_last_error;
pub(super) use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiEntity, FfiVec3, StatusCode, report};
use glam::{IVec3, Vec3};

use crate::bounds_int::BoundsInt;
use crate::tilemap3d::tileset::loaded_tileset as loaded;
use crate::tilemap3d::{
    CellHit, CellOrientation, TileCell3D, TileDef3D, Tilemap3D, TilemapBoundsError3D, Tileset3D,
};

use super::pending::pending_tile;

pub(super) fn with_tilemap(
    entity: FfiEntity,
    f: impl FnOnce(&World, acacia_core::Entity, &Tilemap3D) -> StatusCode,
) -> StatusCode {
    let result = with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(tilemap) = world.get_component::<Tilemap3D>(e) else {
            set_last_error("entity has no Tilemap3D");
            return StatusCode::ComponentNotFound;
        };
        f(world, e, &tilemap)
    });
    result.unwrap_or_else(no_world)
}

pub(super) fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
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
                && let Some(tilemap) = world.get_component_mut::<Tilemap3D>(e)
            {
                let _ = edit(tilemap);
            }
        });
        return StatusCode::Ok;
    }
    with_world_mut(|world| match world.get_component_mut::<Tilemap3D>(e) {
        Some(tilemap) => edit(tilemap),
        None => {
            set_last_error("entity has no Tilemap3D");
            StatusCode::ComponentNotFound
        }
    })
    .unwrap_or_else(no_world)
}

pub(super) fn loaded_tileset(
    world: &World,
    tilemap: &Tilemap3D,
) -> Result<Arc<Tileset3D>, StatusCode> {
    let server = world.get_resource::<AssetServer>();
    loaded(server.as_deref(), tilemap.tileset()).ok_or_else(|| {
        set_last_error("tileset asset is not loaded");
        StatusCode::InvalidArgument
    })
}

pub(super) fn checked_tile(tileset: &Tileset3D, tile_id: i32) -> Result<&TileDef3D, StatusCode> {
    u32::try_from(tile_id)
        .ok()
        .and_then(|id| tileset.tile(id))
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

/// `Ok`, or `InvalidArgument` for a cell edit that would grow the bounds
/// past `i32`.
pub(super) fn bounds_status(result: Result<bool, TilemapBoundsError3D>) -> StatusCode {
    match result {
        Ok(_) => StatusCode::Ok,
        Err(err) => {
            set_last_error(&err.to_string());
            StatusCode::InvalidArgument
        }
    }
}

/// The bounds at `position` with `size`, or `InvalidArgument` when a size
/// is negative or the max corner overflows `i32`.
pub(super) fn checked_bounds(position: IVec3, size: IVec3) -> Result<BoundsInt, StatusCode> {
    BoundsInt::try_new(position, size).ok_or_else(|| {
        set_last_error(&format!(
            "bounds at {position} with size {size} are not representable"
        ));
        StatusCode::InvalidArgument
    })
}

/// `InvalidArgument` when growing `bounds` to hold the cells from `first`
/// to `last` overflows `i32`.
pub(super) fn check_growth(bounds: BoundsInt, first: IVec3, last: IVec3) -> Result<(), StatusCode> {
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
pub(super) fn observed_tile(
    e: acacia_core::Entity,
    tilemap: &Tilemap3D,
    cell: IVec3,
) -> TileCell3D {
    if is_deferred()
        && let Some(tile) = pending_tile(e, cell)
    {
        return tile;
    }
    tilemap.get_tile(cell)
}

pub(super) fn global_transform(
    world: &World,
    e: acacia_core::Entity,
) -> Result<GlobalTransform3D, StatusCode> {
    world
        .get_component::<GlobalTransform3D>(e)
        .map(|transform| *transform)
        .ok_or_else(|| {
            set_last_error("entity has no GlobalTransform3D");
            StatusCode::MissingRequiredComponent
        })
}

pub(super) fn ffi_vec3(v: Vec3) -> FfiVec3 {
    FfiVec3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

/// `v` as a `Vec3`, or `InvalidArgument` naming `what` when it is not
/// finite.
pub(super) fn finite(v: FfiVec3, what: &str) -> Result<Vec3, StatusCode> {
    let v = Vec3::new(v.x, v.y, v.z);
    if v.is_finite() {
        return Ok(v);
    }
    set_last_error(&format!("{what} {v} is not finite"));
    Err(StatusCode::InvalidArgument)
}

/// The tile id crossing the boundary: `-1` for an empty cell.
pub(super) fn tile_id_out(tile: TileCell3D) -> i32 {
    tile.tile_id()
        .and_then(|id| i32::try_from(id).ok())
        .unwrap_or(-1)
}

/// Write a cell value as its tile id (`-1` empty) and orientation index.
pub(super) fn write_tile(
    tile: TileCell3D,
    out_tile: &mut MaybeUninit<i32>,
    out_orientation: &mut MaybeUninit<u8>,
) {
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
    cells: impl Iterator<Item = IVec3>,
    out_cells: &mut [MaybeUninit<[i32; 3]>],
    out_count: &mut MaybeUninit<i32>,
) -> StatusCode {
    let cells: Vec<[i32; 3]> = cells.map(<[i32; 3]>::from).collect();
    let Ok(count) = i32::try_from(cells.len()) else {
        set_last_error(&format!(
            "{} cells are more than an i32 count holds",
            cells.len()
        ));
        return StatusCode::InvalidArgument;
    };
    out_count.write(count);
    let _ = copy_exact(out_cells, &cells);
    StatusCode::Ok
}

/// The outputs of a raycast: the hit cell and face normal, the distance,
/// the cell value, and whether anything was hit.
pub(super) struct HitOutputs<'a> {
    cell: &'a mut MaybeUninit<[i32; 3]>,
    normal: &'a mut MaybeUninit<[i32; 3]>,
    distance: &'a mut MaybeUninit<f32>,
    tile: &'a mut MaybeUninit<i32>,
    orientation: &'a mut MaybeUninit<u8>,
    found: &'a mut MaybeUninit<u8>,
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
        Ok(Self {
            cell: required(cell).map_err(|err| report("out_cell", err))?,
            normal: required(normal).map_err(|err| report("out_normal", err))?,
            distance: required(distance).map_err(|err| report("out_distance", err))?,
            tile: required(tile).map_err(|err| report("out_tile", err))?,
            orientation: required(orientation).map_err(|err| report("out_orientation", err))?,
            found: required(found).map_err(|err| report("out_found", err))?,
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
