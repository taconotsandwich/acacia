//! Visible-tile-range computation for a tilemap layer.
//!
//! Given a tilemap's world-space origin + per-tile world size + grid size,
//! and the active `Camera2D` viewport rect in world space, this module
//! computes the half-open rectangle of tile indices `[min_x..max_x,
//! min_y..max_y]` whose world AABBs intersect the viewport. The render pass
//! uploads exactly that slice of `tiles` to the GPU storage buffer, satisfying
//! the spec's "Tilemap visible tile range is exact" property.
//!
//! Limitations of the pure-logic core:
//! - Tilemaps with rotation or non-uniform scale on their transform are out
//!   of scope. The 2D spec describes the tilemap viewport-cull formula as
//!   axis-aligned; rotated tilemaps fall back to drawing the entire grid in
//!   later stages (or to a coarse AABB cull around the rotated bounds). The
//!   pure logic here only handles axis-aligned layouts.
//! - `tile_world_size` must be strictly positive. Zero or negative values
//!   produce an empty range — a degenerate tilemap can't intersect anything
//!   meaningfully.

use acacia_sprite::Rect2;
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
/// - `tilemap_origin` — world position of the `(0, 0)` tile's min corner.
/// - `tile_world_size` — size of one tile cell in world units
///   (`tileset.tile_size / pixels_per_unit` scaled by the tilemap transform).
/// - `grid_size` — the `Tilemap.size` field.
/// - `viewport` — the camera's world-space viewport rect (from
///   `acacia_sprite::camera2d::viewport_rect`).
pub fn visible_tile_range(
    tilemap_origin: Vec2,
    tile_world_size: Vec2,
    grid_size: UVec2,
    viewport: Rect2,
) -> TileRange {
    if grid_size.x == 0 || grid_size.y == 0 || tile_world_size.x <= 0.0 || tile_world_size.y <= 0.0
    {
        return TileRange::EMPTY;
    }

    let grid_x = grid_size.x as i64;
    let grid_y = grid_size.y as i64;

    let local_min = viewport.min - tilemap_origin;
    let local_max = viewport.max - tilemap_origin;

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

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn cell_world_rect(origin: Vec2, tile_size: Vec2, cx: u32, cy: u32) -> Rect2 {
        let min = origin + Vec2::new(cx as f32 * tile_size.x, cy as f32 * tile_size.y);
        let max = min + tile_size;
        Rect2::new(min, max)
    }

    #[test]
    fn empty_grid_returns_empty_range() {
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::splat(1.0),
            UVec2::ZERO,
            Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0)),
        );
        assert_eq!(range, TileRange::EMPTY);
        assert!(range.is_empty());
    }

    #[test]
    fn zero_tile_size_returns_empty_range() {
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::ZERO,
            UVec2::new(4, 4),
            Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0)),
        );
        assert_eq!(range, TileRange::EMPTY);
    }

    #[test]
    fn viewport_covers_entire_grid_yields_full_range() {
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::splat(1.0),
            UVec2::new(4, 3),
            Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0)),
        );
        assert_eq!(range.min_x, 0);
        assert_eq!(range.max_x, 4);
        assert_eq!(range.min_y, 0);
        assert_eq!(range.max_y, 3);
        assert_eq!(range.cell_count(), 12);
    }

    #[test]
    fn viewport_outside_grid_yields_empty_range() {
        // Viewport sits far to the right of the tilemap.
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::splat(1.0),
            UVec2::new(4, 4),
            Rect2::new(Vec2::new(100.0, 0.0), Vec2::new(200.0, 4.0)),
        );
        assert!(range.is_empty());
    }

    #[test]
    fn viewport_inside_single_tile_yields_one_cell() {
        // 1x1 viewport centered at (2.5, 2.5) hits only tile (2, 2).
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::splat(1.0),
            UVec2::new(8, 8),
            Rect2::new(Vec2::new(2.25, 2.25), Vec2::new(2.75, 2.75)),
        );
        assert_eq!(range.min_x, 2);
        assert_eq!(range.max_x, 3);
        assert_eq!(range.min_y, 2);
        assert_eq!(range.max_y, 3);
    }

    #[test]
    fn viewport_spans_partial_grid_returns_exact_clamped_range() {
        // Tilemap origin at (-10, -10), 8x8 grid, 1x1 tiles. View center at
        // (0, 0), half extents (2.5, 2.5). View rect = [-2.5, 2.5]^2.
        // Local space relative to origin: [7.5, 12.5]^2 (cells 7..13).
        // Clamped to grid: cells 7..8 (only tile (7, 7) intersects).
        let range = visible_tile_range(
            Vec2::splat(-10.0),
            Vec2::splat(1.0),
            UVec2::new(8, 8),
            Rect2::new(Vec2::splat(-2.5), Vec2::splat(2.5)),
        );
        assert_eq!(range.min_x, 7);
        assert_eq!(range.max_x, 8);
        assert_eq!(range.min_y, 7);
        assert_eq!(range.max_y, 8);
    }

    #[test]
    fn viewport_on_cell_boundary_uses_half_open_semantics() {
        // Viewport [0, 2] x [0, 2] exactly: should include cells (0, 0) and
        // (1, 1) and the two corner cells. The cell at (2, *) is *not* part
        // of the visible set because its min edge sits on view.max — same
        // half-open convention `Rect2` uses for `contains`.
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::splat(1.0),
            UVec2::new(4, 4),
            Rect2::new(Vec2::ZERO, Vec2::splat(2.0)),
        );
        assert_eq!(range.min_x, 0);
        assert_eq!(range.max_x, 2);
        assert_eq!(range.min_y, 0);
        assert_eq!(range.max_y, 2);
    }

    #[test]
    fn negative_origin_shifts_visible_window() {
        // Origin at (-2, -2), 1x1 tiles, 4x4 grid → grid spans world
        // [-2, 2]^2. Viewport [-3, 0] x [-3, 0] should include cells
        // (0, 0), (0, 1), (1, 0), (1, 1).
        let range = visible_tile_range(
            Vec2::splat(-2.0),
            Vec2::splat(1.0),
            UVec2::new(4, 4),
            Rect2::new(Vec2::splat(-3.0), Vec2::splat(0.0)),
        );
        assert_eq!(range.min_x, 0);
        assert_eq!(range.max_x, 2);
        assert_eq!(range.min_y, 0);
        assert_eq!(range.max_y, 2);
    }

    #[test]
    fn non_square_tile_size_handled_per_axis() {
        // 2-wide, 3-tall tiles, 4x4 grid at origin. Viewport [0, 4] x [0, 6]
        // should include cells x ∈ [0, 2), y ∈ [0, 2).
        let range = visible_tile_range(
            Vec2::ZERO,
            Vec2::new(2.0, 3.0),
            UVec2::new(4, 4),
            Rect2::new(Vec2::ZERO, Vec2::new(4.0, 6.0)),
        );
        assert_eq!(range.min_x, 0);
        assert_eq!(range.max_x, 2);
        assert_eq!(range.min_y, 0);
        assert_eq!(range.max_y, 2);
    }

    proptest! {
        /// Spec property (the design notes §Phase Gate, lines 824–826): the visible
        /// range contains exactly the set of tiles whose world AABB intersects
        /// the viewport. Verified by enumerating all cells of a small grid
        /// and comparing direct intersection-set against `visible_tile_range`.
        #[test]
        fn visible_range_matches_brute_force_intersection_check(
            origin_x in -50.0_f32..50.0,
            origin_y in -50.0_f32..50.0,
            tile_w in 0.25_f32..4.0,
            tile_h in 0.25_f32..4.0,
            grid_w in 1u32..16,
            grid_h in 1u32..16,
            view_min_x in -100.0_f32..100.0,
            view_min_y in -100.0_f32..100.0,
            view_w in 0.1_f32..200.0,
            view_h in 0.1_f32..200.0,
        ) {
            let origin = Vec2::new(origin_x, origin_y);
            let tile_size = Vec2::new(tile_w, tile_h);
            let grid = UVec2::new(grid_w, grid_h);
            let viewport = Rect2::new(
                Vec2::new(view_min_x, view_min_y),
                Vec2::new(view_min_x + view_w, view_min_y + view_h),
            );

            let range = visible_tile_range(origin, tile_size, grid, viewport);

            // Brute-force expected set: every cell whose world AABB
            // intersects the viewport.
            let mut expected = std::collections::BTreeSet::new();
            for cy in 0..grid_h {
                for cx in 0..grid_w {
                    let aabb = cell_world_rect(origin, tile_size, cx, cy);
                    if aabb.intersects(&viewport) {
                        expected.insert((cx, cy));
                    }
                }
            }

            // Computed set from the range.
            let mut actual = std::collections::BTreeSet::new();
            for cy in range.min_y..range.max_y {
                for cx in range.min_x..range.max_x {
                    actual.insert((cx, cy));
                }
            }

            // The range must SUPERSET the expected set (no missed visible
            // tiles) and not introduce phantom cells outside the viewport.
            // Because we round outward (`floor` / `ceil`), one column/row of
            // extra cells is allowed only when the viewport boundary aligns
            // exactly on a cell edge — but those cells still pass the
            // half-open intersection test in `Rect2`, so equality must hold.
            prop_assert_eq!(actual, expected);
        }
    }
}
