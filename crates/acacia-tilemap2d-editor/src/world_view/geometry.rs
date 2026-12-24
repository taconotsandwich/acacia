//! Where the World View finds a tilemap's cells: the 2D hit test.

use acacia_tilemap::{Tilemap2D, Tileset2D};
use glam::{IVec2, Vec2};

/// Whether `tileset`'s tiles have a size at `ppu`.
fn has_size(tileset: &Tileset2D, ppu: f32) -> bool {
    let size = tileset.tile_size();
    size.x != 0 && size.y != 0 && ppu > 0.0
}

/// Map a world-space point to the cell of `tilemap`'s bounds that owns it,
/// for every projection and stagger, through the tilemap's own local to
/// cell inverse: the math the renderer and collider placement use.
pub(super) fn world_to_cell(
    world_pt: Vec2,
    origin: Vec2,
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    ppu: f32,
) -> Option<IVec2> {
    let bounds = tilemap.cell_bounds();
    if bounds.is_empty() || !has_size(tileset, ppu) {
        return None;
    }
    let cell = tilemap.local_to_tile(world_pt - origin, tileset, ppu);
    bounds.contains(cell).then_some(cell)
}

/// Test whether world-space point `world_pt` lands on an occupied tile of a
/// tilemap layer. The clicked cell is resolved by [`world_to_cell`] and the
/// test reports a hit only when that cell is in bounds and occupied.
pub(super) fn tilemap_world_hit(
    world_pt: Vec2,
    origin: Vec2,
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    ppu: f32,
) -> bool {
    match world_to_cell(world_pt, origin, tilemap, tileset, ppu) {
        Some(cell) => !tilemap.get_tile(cell).is_empty(),
        None => false,
    }
}

#[cfg(test)]
#[path = "../tests/world_view/geometry.rs"]
mod tests;
