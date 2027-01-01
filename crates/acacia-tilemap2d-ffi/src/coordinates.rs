use acacia_core::{Vector2, Vector2Int};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out, copy_exact, out_slice};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::transform2d::world::world_transform_2d;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use acacia_tilemap::{Tilemap2D, Tileset2D};
use std::sync::Arc;

use crate::common::{loaded_tileset, with_tilemap};

/// What the tilemap's cell math takes beside the tilemap: its loaded
/// tileset and the world's pixels per unit.
struct CellMath {
    tileset: Arc<Tileset2D>,
    pixels_per_unit: f32,
}

impl CellMath {
    fn of(world: &World, tilemap: &Tilemap2D) -> Result<Self, StatusCode> {
        let tileset = loaded_tileset(world, tilemap)?;
        if tileset.tile_size().x == 0 || tileset.tile_size().y == 0 {
            set_last_error("tileset tile size is zero");
            return Err(StatusCode::InternalError);
        }
        let ppu = world
            .get_resource::<PixelsPerUnit>()
            .map(|p| p.0)
            .unwrap_or(DEFAULT_PIXELS_PER_UNIT);
        if ppu.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            set_last_error("PixelsPerUnit must be positive");
            return Err(StatusCode::InternalError);
        }
        Ok(Self {
            tileset,
            pixels_per_unit: ppu,
        })
    }

    fn tile_to_local(&self, tilemap: &Tilemap2D, cell: Vector2Int) -> Vector2 {
        tilemap.tile_to_local(cell, &self.tileset, self.pixels_per_unit)
    }

    fn local_to_tile(&self, tilemap: &Tilemap2D, local: Vector2) -> Vector2Int {
        tilemap.local_to_tile(local, &self.tileset, self.pixels_per_unit)
    }
}

/// The tilemap's world-space frame: its grid origin and its cell math.
struct MapFrame {
    origin: Vector2,
    math: CellMath,
}

fn map_frame(world: &World, e: acacia_core::Entity, tilemap: &Tilemap2D) -> Result<MapFrame, StatusCode> {
    let Some(transform) = world_transform_2d(world, e) else {
        set_last_error("entity has no WorldTransform2D");
        return Err(StatusCode::MissingRequiredComponent);
    };
    Ok(MapFrame {
        origin: transform.position(),
        math: CellMath::of(world, tilemap)?,
    })
}

/// Convert a world position to the containing cell using the tilemap's global
/// transform, projection, stagger, and tile size. Pure math: out-of-range cells are
/// returned, not clamped, so callers range-check against the grid size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_world_to_tile(
    entity: FfiEntity,
    world_position: FfiVec2,
    out_x: Out<'_, i32>,
    out_y: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_x.is_null() {
            return report("out_x", ArgError::Null { len: None });
        }
        if out_y.is_null() {
            return report("out_y", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, e, tilemap| {
            let frame = match map_frame(world, e, tilemap) {
                Ok(frame) => frame,
                Err(status) => return status,
            };
            let local = Vector2::new(world_position.x, world_position.y) - frame.origin;
            let cell = frame.math.local_to_tile(tilemap, local);
            out_x.write(cell.x);
            out_y.write(cell.y);
            StatusCode::Ok
        })
    })
}

/// Convert a cell to its world-space centre using the tilemap's global
/// transform, projection, stagger, and tile size. Pure math: out-of-range cells are
/// accepted.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_to_world(
    entity: FfiEntity,
    cell_x: i32,
    cell_y: i32,
    out_world_position: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_world_position.is_null() {
            return report("out_world_position", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, e, tilemap| {
            let frame = match map_frame(world, e, tilemap) {
                Ok(frame) => frame,
                Err(status) => return status,
            };
            let centre = frame.origin + frame.math.tile_to_local(tilemap, Vector2Int::new(cell_x, cell_y));
            out_world_position.write(FfiVec2 {
                x: centre.x,
                y: centre.y,
            });
            StatusCode::Ok
        })
    })
}

/// Convert a tilemap-local position to the cell that holds it, with the
/// tilemap's projection, stagger and tile size. `InvalidArgument` when the
/// position is not finite. Pure math: out-of-range cells are returned, not
/// clamped.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_local_to_tile(
    entity: FfiEntity,
    local_position: FfiVec2,
    out_x: Out<'_, i32>,
    out_y: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_x.is_null() {
            return report("out_x", ArgError::Null { len: None });
        }
        if out_y.is_null() {
            return report("out_y", ArgError::Null { len: None });
        }
        let local = Vector2::new(local_position.x, local_position.y);
        if !local.is_finite() {
            set_last_error(&format!("local position {local} is not finite"));
            return StatusCode::InvalidArgument;
        }
        with_tilemap(entity, |world, _, tilemap| {
            let cell = match CellMath::of(world, tilemap) {
                Ok(math) => math.local_to_tile(tilemap, local),
                Err(status) => return status,
            };
            out_x.write(cell.x);
            out_y.write(cell.y);
            StatusCode::Ok
        })
    })
}

/// Convert a cell to its tilemap-local centre, with the tilemap's
/// projection, stagger and tile size. Pure math: out-of-range cells are
/// accepted.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_to_local(
    entity: FfiEntity,
    cell_x: i32,
    cell_y: i32,
    out_local_position: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_local_position.is_null() {
            return report("out_local_position", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, _, tilemap| {
            let centre = match CellMath::of(world, tilemap) {
                Ok(math) => math.tile_to_local(tilemap, Vector2Int::new(cell_x, cell_y)),
                Err(status) => return status,
            };
            out_local_position.write(FfiVec2 {
                x: centre.x,
                y: centre.y,
            });
            StatusCode::Ok
        })
    })
}

/// Read the cells around `(cell_x, cell_y)` as `x, y` pairs, in the order
/// `Tilemap2D::neighbors` gives: four or six edge neighbours, then any
/// corner neighbours. `out_count` always receives the count, at most 8; the
/// cells are copied into `out_cells` only when `capacity` cells fit them
/// all. Pure math: cells outside the bounds are listed.
///
/// # Safety
///
/// `out_cells` must point to `capacity * 2` writable `i32`s; it may be null
/// only when `capacity` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_neighbors(
    entity: FfiEntity,
    cell_x: i32,
    cell_y: i32,
    out_cells: *mut i32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_cells` as `capacity` writable `x, y` pairs of
        // `i32`, or null with a zero capacity.
        let out_cells = match unsafe { out_slice(out_cells.cast::<[i32; 2]>(), capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_cells", err),
        };
        with_tilemap(entity, |_, _, tilemap| {
            let cells: Vec<[i32; 2]> = tilemap
                .neighbors(Vector2Int::new(cell_x, cell_y))
                .map(<[i32; 2]>::from)
                .collect();
            out_count.write(cells.len() as i32);
            let _ = copy_exact(out_cells, &cells);
            StatusCode::Ok
        })
    })
}
