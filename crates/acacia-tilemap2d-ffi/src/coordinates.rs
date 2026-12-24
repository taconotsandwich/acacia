use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, Out};
use acacia_render2d::{DEFAULT_PIXELS_PER_UNIT, PixelsPerUnit};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::transform2d::world::world_transform_2d;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode, report};
use acacia_tilemap::{Tilemap2D, TilemapProjection};
use glam::{IVec2, Vec2};

use crate::common::{loaded_tileset, with_tilemap};

/// The tilemap's world-space frame: grid origin, per-cell world size, and
/// projection. Everything the shared `TilemapProjection` cell<->local math needs.
struct MapFrame {
    origin: Vec2,
    tile_world_size: Vec2,
    projection: TilemapProjection,
}

fn map_frame(world: &World, e: acacia_core::Entity, tilemap: &Tilemap2D) -> Result<MapFrame, StatusCode> {
    let Some(transform) = world_transform_2d(world, e) else {
        set_last_error("entity has no WorldTransform2D");
        return Err(StatusCode::MissingRequiredComponent);
    };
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
    Ok(MapFrame {
        origin: transform.position(),
        tile_world_size: Vec2::new(tileset.tile_size().x as f32, tileset.tile_size().y as f32) / ppu,
        projection: tilemap.projection(),
    })
}

/// Convert a world position to the containing cell using the tilemap's global
/// transform, projection, and tile size. Pure math: out-of-range cells are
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
            let local = Vec2::new(world_position.x, world_position.y) - frame.origin;
            let cell = frame.projection.cell_from_local(local, frame.tile_world_size);
            out_x.write(cell.x);
            out_y.write(cell.y);
            StatusCode::Ok
        })
    })
}

/// Convert a cell to its world-space centre using the tilemap's global
/// transform, projection, and tile size. Pure math: out-of-range cells are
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
            let centre = frame.origin
                + frame
                    .projection
                    .cell_centre_local(IVec2::new(cell_x, cell_y), frame.tile_world_size);
            out_world_position.write(FfiVec2 {
                x: centre.x,
                y: centre.y,
            });
            StatusCode::Ok
        })
    })
}
