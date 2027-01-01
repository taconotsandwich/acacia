//! Where the World View finds a tilemap's cells: the 2D hit test and the
//! cell outlines of the grid overlay.

use acacia_core::RectInt;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_tilemap::engine::tilemap2d::tilemap_2d_tile_outline;
use acacia_tilemap::{Tilemap2D, Tileset2D};
use glam::{IVec2, Vec2};

/// The most cells the grid overlay outlines; a view holding more draws
/// lines closer than a cell's pixels and gets no grid.
pub(super) const MAX_GRID_CELLS: usize = 4096;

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
    let cell = tilemap.local_to_tile((world_pt - origin).to_script(), tileset, ppu);
    bounds.contains(cell).then_some(cell.to_glam())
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
        Some(cell) => !tilemap.get_tile(cell.to_script()).is_empty(),
        None => false,
    }
}

/// The world-space edges of the outlines of `tilemap`'s cells inside its
/// bounds that a view of world rectangle `view` (min x, min y, max x, max
/// y) may show: the cells around the view's corners, one cell wider. Empty
/// when more than [`MAX_GRID_CELLS`] would draw.
pub(super) fn grid_edges(
    origin: Vec2,
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    ppu: f32,
    view: [f32; 4],
) -> Vec<(Vec2, Vec2)> {
    let bounds = tilemap.cell_bounds();
    if bounds.is_empty() || !has_size(tileset, ppu) {
        return Vec::new();
    }
    let corners = [
        [view[0], view[1]],
        [view[2], view[1]],
        [view[0], view[3]],
        [view[2], view[3]],
    ]
    .map(|corner| {
        tilemap
            .local_to_tile((Vec2::from_array(corner) - origin).to_script(), tileset, ppu)
            .to_glam()
    });
    let low = corners
        .iter()
        .copied()
        .fold(IVec2::MAX, IVec2::min)
        .saturating_sub(IVec2::ONE);
    let high = corners
        .iter()
        .copied()
        .fold(IVec2::MIN, IVec2::max)
        .saturating_add(IVec2::splat(2));
    let Some(shown) = RectInt::try_from_min_max(low.to_script(), high.to_script()) else {
        return Vec::new();
    };
    let cells = bounds.intersect(shown);
    if cells.cell_count() > MAX_GRID_CELLS {
        return Vec::new();
    }
    let mut edges = Vec::new();
    for cell in cells.cells() {
        let outline = tilemap_2d_tile_outline(tilemap, cell.to_glam(), tileset, ppu);
        for (index, &corner) in outline.iter().enumerate() {
            let next = outline[(index + 1) % outline.len()];
            edges.push((origin + corner, origin + next));
        }
    }
    edges
}

#[cfg(test)]
#[path = "../tests/world_view/geometry.rs"]
mod tests;
