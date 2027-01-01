//! Visible-tile-range computation for a tilemap layer.
//!
//! Given a tilemap's world-space origin + per-tile world size + grid size,
//! and the active `Camera2D` viewport rect in world space, this module
//! computes the half-open rectangle of tile indices `[min_x..max_x,
//! min_y..max_y]` whose world AABBs intersect the viewport. The tilemap draw
//! covers exactly that slice of the cell grid resident on the GPU.
//!
//! Limitations of the pure-logic core:
//! - Tilemaps with rotation or non-uniform scale on their transform are out
//!   of scope. The viewport-cull formula is axis-aligned; rotated tilemaps
//!   fall back to drawing the entire grid in
//!   later stages (or to a coarse AABB cull around the rotated bounds). The
//!   pure logic here only handles axis-aligned layouts.
//! - `tile_world_size` must be strictly positive. Zero or negative values
//!   produce an empty range — a degenerate tilemap can't intersect anything
//!   meaningfully.

use acacia_core::Rect;
use acacia_core::engine::ToGlam;
use glam::{UVec2, Vec2};

/// A half-open rectangle of tile indices. Iterate as
/// `for ty in min_y..max_y { for tx in min_x..max_x { ... } }`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TileRange {
    pub min_x: u32,
    pub max_x: u32,
    pub min_y: u32,
    pub max_y: u32,
}

impl TileRange {
    pub const EMPTY: Self = Self {
        min_x: 0,
        max_x: 0,
        min_y: 0,
        max_y: 0,
    };

    pub fn width(&self) -> u32 {
        self.max_x.saturating_sub(self.min_x)
    }

    pub fn height(&self) -> u32 {
        self.max_y.saturating_sub(self.min_y)
    }

    pub fn cell_count(&self) -> usize {
        (self.width() as usize).saturating_mul(self.height() as usize)
    }

    pub fn is_empty(&self) -> bool {
        self.width() == 0 || self.height() == 0
    }
}

/// Compute the visible tile range for an axis-aligned tilemap layer.
///
/// Inputs:
/// - `tilemap_origin` — world position of the first cell's min corner; for
///   a tilemap, the min cell of `Tilemap2D::cell_bounds`. The range counts
///   cells from there.
/// - `tile_world_size` — size of one tile cell in world units
///   (`tileset.tile_size / pixels_per_unit` scaled by the tilemap transform).
/// - `grid_size` — the cell count on each axis, the size of
///   `Tilemap2D::cell_bounds`.
/// - `viewport` — the camera's world-space viewport rect (from
///   `acacia_render2d::camera2d::viewport_rect`).
pub fn visible_tile_range(tilemap_origin: Vec2, tile_world_size: Vec2, grid_size: UVec2, viewport: Rect) -> TileRange {
    if grid_size.x == 0 || grid_size.y == 0 || tile_world_size.x <= 0.0 || tile_world_size.y <= 0.0 {
        return TileRange::EMPTY;
    }

    let grid_x = grid_size.x as i64;
    let grid_y = grid_size.y as i64;

    let local_min = viewport.min().to_glam() - tilemap_origin;
    let local_max = viewport.max().to_glam() - tilemap_origin;

    // A cell `(cx, cy)` covers world AABB `[origin + (cx, cy)·s, origin + (cx+1, cy+1)·s]`.
    // The AABB intersects the viewport iff
    //   cell_max > view_min  &&  cell_min < view_max
    // which solves to:
    //   cx > (view_min.x - origin.x) / s.x - 1
    //   cx < (view_max.x - origin.x) / s.x
    // Integer rounding: floor(local_min / s) gives the smallest cell that may
    // overlap; ceil(local_max / s) gives one past the largest.
    let fx0 = (local_min.x / tile_world_size.x).floor() as i64;
    let fy0 = (local_min.y / tile_world_size.y).floor() as i64;
    let fx1 = (local_max.x / tile_world_size.x).ceil() as i64;
    let fy1 = (local_max.y / tile_world_size.y).ceil() as i64;

    let min_x = fx0.max(0).min(grid_x) as u32;
    let max_x = fx1.max(0).min(grid_x) as u32;
    let min_y = fy0.max(0).min(grid_y) as u32;
    let max_y = fy1.max(0).min(grid_y) as u32;

    // A degenerate clamp (`min == max`) is a legitimate empty range.
    TileRange {
        min_x,
        max_x: max_x.max(min_x),
        min_y,
        max_y: max_y.max(min_y),
    }
}

/// Visible tile range for an isometric tilemap layer.
///
/// For iso layouts, tile `(gx, gy)`'s centre lives at
/// `origin + ((gx - gy) * tw / 2, -(gx + gy) * th / 2)` — rows grow toward
/// the viewer (down-screen in a +Y-up world). The viewport's
/// four corners are inverse-projected into tile-space, the resulting
/// bounding box is expanded by ±1 cell to cover diamond overlap on the
/// edges, and the result is clamped to the grid bounds.
///
/// Returns an empty range when the grid or `tile_world_size` is degenerate.
pub fn visible_tile_range_iso(
    tilemap_origin: Vec2,
    tile_world_size: Vec2,
    grid_size: UVec2,
    viewport: Rect,
) -> TileRange {
    if grid_size.x == 0 || grid_size.y == 0 || tile_world_size.x <= 0.0 || tile_world_size.y <= 0.0 {
        return TileRange::EMPTY;
    }
    let grid_x = grid_size.x as i64;
    let grid_y = grid_size.y as i64;

    let corners = [
        viewport.min().to_glam() - tilemap_origin,
        (Vec2::new(viewport.max().x, viewport.min().y) - tilemap_origin),
        Vec2::new(viewport.min().x, viewport.max().y) - tilemap_origin,
        viewport.max().to_glam() - tilemap_origin,
    ];

    let mut min_gx = f32::INFINITY;
    let mut max_gx = f32::NEG_INFINITY;
    let mut min_gy = f32::INFINITY;
    let mut max_gy = f32::NEG_INFINITY;
    for c in corners {
        let g = acacia_tilemap_core::iso_local_to_grid(c, tile_world_size);
        min_gx = min_gx.min(g.x);
        max_gx = max_gx.max(g.x);
        min_gy = min_gy.min(g.y);
        max_gy = max_gy.max(g.y);
    }

    // Expand by ±1 cell to cover diamond overlap on the visible edges:
    // a cell whose centre lies just outside the viewport may still have its
    // diamond corners poking in.
    let fx0 = min_gx.floor() as i64 - 1;
    let fy0 = min_gy.floor() as i64 - 1;
    let fx1 = max_gx.ceil() as i64 + 1;
    let fy1 = max_gy.ceil() as i64 + 1;

    let min_x = fx0.max(0).min(grid_x) as u32;
    let max_x = fx1.max(0).min(grid_x) as u32;
    let min_y = fy0.max(0).min(grid_y) as u32;
    let max_y = fy1.max(0).min(grid_y) as u32;

    TileRange {
        min_x,
        max_x: max_x.max(min_x),
        min_y,
        max_y: max_y.max(min_y),
    }
}

/// Visible tile range for a staggered or hexagonal tilemap layer.
///
/// Local cell `(gx, gy)` sits at `origin + (gx * pitch.x, -gy * pitch.y)`
/// when its line does not shift, rows growing down-screen; a shifted line
/// sits half a cell over. `reach` bounds how far any cell's quad extends
/// from that unshifted centre on each axis, shift included. A cell is in
/// the range when its unshifted centre lies within `reach` of the viewport.
///
/// Returns an empty range when the grid or `pitch` is degenerate.
#[cfg(feature = "render")]
pub(crate) fn visible_tile_range_staggered(
    tilemap_origin: Vec2,
    pitch: Vec2,
    reach: Vec2,
    grid_size: UVec2,
    viewport: Rect,
) -> TileRange {
    if grid_size.x == 0 || grid_size.y == 0 || pitch.x <= 0.0 || pitch.y <= 0.0 {
        return TileRange::EMPTY;
    }
    let local_min = viewport.min().to_glam() - reach - tilemap_origin;
    let local_max = viewport.max().to_glam() + reach - tilemap_origin;
    let clamp = |value: f32, len: u32| (value as i64).clamp(0, len as i64) as u32;
    let min_x = clamp((local_min.x / pitch.x).floor(), grid_size.x);
    let max_x = clamp((local_max.x / pitch.x).floor() + 1.0, grid_size.x);
    let min_y = clamp((-local_max.y / pitch.y).floor(), grid_size.y);
    let max_y = clamp((-local_min.y / pitch.y).floor() + 1.0, grid_size.y);
    TileRange {
        min_x,
        max_x: max_x.max(min_x),
        min_y,
        max_y: max_y.max(min_y),
    }
}

#[cfg(test)]
#[path = "tests/visible_range/mod.rs"]
mod tests;
