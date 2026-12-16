//! Where the World View's 2D picking finds a tilemap's cells.

use acacia_core::RectInt;
use acacia_tilemap::{Tilemap2D, TilemapProjection};
use glam::{IVec2, UVec2, Vec2};

/// Map a world-space point to the grid cell inside `bounds` that owns it, for
/// either tilemap projection. This is the single inverse of the render path's
/// cell-to-world placement, shared by every world-to-cell consumer.
pub(super) fn world_to_cell(
    world_pt: Vec2,
    origin: Vec2,
    bounds: RectInt,
    tile_size_px: UVec2,
    ppu: f32,
    projection: TilemapProjection,
) -> Option<IVec2> {
    if bounds.is_empty() || tile_size_px.x == 0 || tile_size_px.y == 0 {
        return None;
    }
    let tw = tile_size_px.x as f32 / ppu;
    let th = tile_size_px.y as f32 / ppu;
    if tw <= 0.0 || th <= 0.0 {
        return None;
    }
    let local = world_pt - origin;

    // Delegate to the shared projection inverse (`TilemapProjection::cell_from_local`)
    // so the editor picker uses the exact cell-to-world math the tilemap
    // renderer and collider placement use.
    let cell = projection.cell_from_local(local, Vec2::new(tw, th));
    bounds.contains(cell).then_some(cell)
}

/// Test whether world-space point `world_pt` lands on an occupied tile of a
/// tilemap layer. The clicked cell is resolved by [`world_to_cell`] and the
/// test reports a hit only when that cell is in bounds and occupied.
pub(super) fn tilemap_world_hit(
    world_pt: Vec2,
    origin: Vec2,
    tilemap: &Tilemap2D,
    tile_size_px: UVec2,
    ppu: f32,
) -> bool {
    match world_to_cell(
        world_pt,
        origin,
        tilemap.cell_bounds(),
        tile_size_px,
        ppu,
        tilemap.projection(),
    ) {
        Some(cell) => !tilemap.get_tile(cell).is_empty(),
        None => false,
    }
}

#[cfg(test)]
#[path = "../tests/world_view/geometry.rs"]
mod tests;
