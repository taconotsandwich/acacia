use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::World;
use acacia_render2d::{PixelsPerUnit, DEFAULT_PIXELS_PER_UNIT};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, FfiVec2, StatusCode};
use glam::{IVec2, Vec2};

use crate::{Projection, Tilemap2D};

use super::common::{loaded_tileset, with_tilemap};

/// The tilemap's world-space frame: grid origin, per-cell world size, and
/// projection. Everything the shared `Projection` cell<->local math needs.
struct MapFrame {
    origin: Vec2,
    tile_world_size: Vec2,
    projection: Projection,
}

fn map_frame(
    world: &World,
    e: acacia_core::Entity,
    tilemap: &Tilemap2D,
) -> Result<MapFrame, StatusCode> {
    let Some(transform) = world.get_component::<GlobalTransform2D>(e) else {
        set_last_error("entity has no GlobalTransform2D");
        return Err(StatusCode::MissingRequiredComponent);
    };
    let tileset = loaded_tileset(world, tilemap)?;
    if tileset.tile_size.x == 0 || tileset.tile_size.y == 0 {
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
        origin: transform.position,
        tile_world_size: Vec2::new(tileset.tile_size.x as f32, tileset.tile_size.y as f32) / ppu,
        projection: tilemap.projection(),
    })
}

/// Convert a world position to the containing cell using the tilemap's global
/// transform, projection, and tile size. Pure math: out-of-range cells are
/// returned, not clamped, so callers range-check against the grid size.
///
/// # Safety
///
/// `out_x` and `out_y` must be valid, writable `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_world_to_tile(
    entity: FfiEntity,
    world_position: FfiVec2,
    out_x: *mut i32,
    out_y: *mut i32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() {
        set_last_error("null cell output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, e, tilemap| {
        let frame = match map_frame(world, e, tilemap) {
            Ok(frame) => frame,
            Err(status) => return status,
        };
        let local = Vec2::new(world_position.x, world_position.y) - frame.origin;
        let cell = frame
            .projection
            .cell_from_local(local, frame.tile_world_size);
        unsafe {
            *out_x = cell.x;
            *out_y = cell.y;
        }
        StatusCode::Ok
    })
}

/// Convert a cell to its world-space centre using the tilemap's global
/// transform, projection, and tile size. Pure math: out-of-range cells are
/// accepted.
///
/// # Safety
///
/// `out_world_position` must be a valid, writable `FfiVec2` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_to_world(
    entity: FfiEntity,
    cell_x: i32,
    cell_y: i32,
    out_world_position: *mut FfiVec2,
) -> StatusCode {
    if out_world_position.is_null() {
        set_last_error("null world output pointer");
        return StatusCode::InvalidArgument;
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
        unsafe {
            *out_world_position = FfiVec2 {
                x: centre.x,
                y: centre.y,
            };
        }
        StatusCode::Ok
    })
}
