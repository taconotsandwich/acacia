use super::*;
use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use proptest::prelude::*;

fn cell_world_rect(origin: Vec2, tile_size: Vec2, cx: u32, cy: u32) -> Rect {
    let min = origin + Vec2::new(cx as f32 * tile_size.x, cy as f32 * tile_size.y);
    let max = min + tile_size;
    Rect::from_min_max(min.to_script(), max.to_script())
}

#[test]
fn empty_grid_returns_empty_range() {
    let range = visible_tile_range(
        Vec2::ZERO,
        Vec2::splat(1.0),
        UVec2::ZERO,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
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
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    );
    assert_eq!(range, TileRange::EMPTY);
}

#[test]
fn single_degenerate_axis_returns_empty_range() {
    let viewport = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    assert_eq!(
        visible_tile_range(Vec2::ZERO, Vec2::splat(1.0), UVec2::new(4, 0), viewport),
        TileRange::EMPTY
    );
    assert_eq!(
        visible_tile_range(Vec2::ZERO, Vec2::splat(1.0), UVec2::new(0, 4), viewport),
        TileRange::EMPTY
    );
    assert_eq!(
        visible_tile_range(Vec2::ZERO, Vec2::new(0.0, 1.0), UVec2::new(4, 4), viewport),
        TileRange::EMPTY
    );
    assert_eq!(
        visible_tile_range(Vec2::ZERO, Vec2::new(1.0, 0.0), UVec2::new(4, 4), viewport),
        TileRange::EMPTY
    );
}

#[test]
fn viewport_covers_entire_grid_yields_full_range() {
    let range = visible_tile_range(
        Vec2::ZERO,
        Vec2::splat(1.0),
        UVec2::new(4, 3),
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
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
        Rect::from_min_max(Vector2::new(100.0, 0.0), Vector2::new(200.0, 4.0)),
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
        Rect::from_min_max(Vector2::new(2.25, 2.25), Vector2::new(2.75, 2.75)),
    );
    assert_eq!(range.min_x, 2);
    assert_eq!(range.max_x, 3);
    assert_eq!(range.min_y, 2);
    assert_eq!(range.max_y, 3);
}

#[test]
fn viewport_spans_partial_grid_returns_exact_clamped_range() {
    // Tilemap2D origin at (-10, -10), 8x8 grid, 1x1 tiles. View center at
    // (0, 0), half extents (2.5, 2.5). View rect = [-2.5, 2.5]^2.
    // Local space relative to origin: [7.5, 12.5]^2 (cells 7..13).
    // Clamped to grid: cells 7..8 (only tile (7, 7) intersects).
    let range = visible_tile_range(
        Vec2::splat(-10.0),
        Vec2::splat(1.0),
        UVec2::new(8, 8),
        Rect::from_min_max(Vector2::splat(-2.5), Vector2::splat(2.5)),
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
    // of the visible set because its min edge sits on view.max() — same
    // half-open convention `Rect` uses for `contains`.
    let range = visible_tile_range(
        Vec2::ZERO,
        Vec2::splat(1.0),
        UVec2::new(4, 4),
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(2.0)),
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
        Rect::from_min_max(Vector2::splat(-3.0), Vector2::splat(0.0)),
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
        Rect::from_min_max(Vector2::ZERO, Vector2::new(4.0, 6.0)),
    );
    assert_eq!(range.min_x, 0);
    assert_eq!(range.max_x, 2);
    assert_eq!(range.min_y, 0);
    assert_eq!(range.max_y, 2);
}

#[test]
fn iso_empty_grid_returns_empty_range() {
    let range = visible_tile_range_iso(
        Vec2::ZERO,
        Vec2::splat(1.0),
        UVec2::ZERO,
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    );
    assert_eq!(range, TileRange::EMPTY);
}

#[test]
fn iso_zero_tile_size_returns_empty_range() {
    let range = visible_tile_range_iso(
        Vec2::ZERO,
        Vec2::ZERO,
        UVec2::new(4, 4),
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    );
    assert_eq!(range, TileRange::EMPTY);
}

#[test]
fn iso_viewport_covers_full_grid_yields_full_range() {
    // 4x4 iso grid with 2x1 tiles: the grid diamond spans
    // x ∈ [-3, 3], y ∈ [-3.5, 0] in world space (tile centres are at
    // ((gx-gy)*1, -(gx+gy)*0.5)). A big viewport covers it all.
    let range = visible_tile_range_iso(
        Vec2::ZERO,
        Vec2::new(2.0, 1.0),
        UVec2::new(4, 4),
        Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0)),
    );
    assert_eq!(range.min_x, 0);
    assert_eq!(range.max_x, 4);
    assert_eq!(range.min_y, 0);
    assert_eq!(range.max_y, 4);
}

#[test]
fn iso_viewport_outside_grid_yields_empty_range() {
    // Iso 4x4 grid at origin with 2x1 tiles spans roughly
    // x ∈ [-3, 3], y ∈ [-3.5, 0]. Viewport far to the right.
    let range = visible_tile_range_iso(
        Vec2::ZERO,
        Vec2::new(2.0, 1.0),
        UVec2::new(4, 4),
        Rect::from_min_max(Vector2::new(100.0, 0.0), Vector2::new(200.0, 4.0)),
    );
    assert!(range.is_empty(), "got non-empty range {:?}", range);
}

#[test]
fn iso_bbox_for_pinhole_viewport_stays_small_and_includes_target_cell() {
    // A near-zero-size viewport over world (0, -4) on a 9x9 iso grid
    // (tile_world = 1x1) hits the cell whose centre is
    // (gx-gy, -(gx+gy))*0.5 = (0, -4) → gx = gy = 4. After the ±1 margin
    // and ceil/floor of the float-bbox the range may extend a couple of
    // cells either way, but should never blow up beyond the inverse-iso
    // bbox + 2 margin cells.
    let range = visible_tile_range_iso(
        Vec2::ZERO,
        Vec2::splat(1.0),
        UVec2::new(9, 9),
        Rect::from_min_max(Vector2::new(0.0, -4.01), Vector2::new(0.01, -4.0)),
    );
    // Target cell (4, 4) is included.
    assert!(
        range.min_x <= 4 && 4 < range.max_x && range.min_y <= 4 && 4 < range.max_y,
        "target cell (4,4) missing from range {range:?}"
    );
    // Range stays compact: at most ~4 cells per axis (1 cell + margin +
    // float-rounding slack).
    assert!(
        range.width() <= 4 && range.height() <= 4,
        "iso pinhole range {range:?} blew up beyond expected margin"
    );
}

#[test]
fn iso_visible_range_brute_force_covers_intersecting_cells() {
    // Brute-force: enumerate every cell of a small iso grid, compute
    // its world AABB, check if it intersects the viewport, and assert
    // every such cell is inside the computed range. Margin allows the
    // range to include extra cells that don't actually intersect.
    let origin = Vec2::new(-5.0, -2.0);
    let tile_size = Vec2::new(2.0, 1.0);
    let grid = UVec2::new(8, 8);
    let viewport = Rect::from_min_max(Vector2::new(-3.0, -6.0), Vector2::new(2.0, -2.0));

    let range = visible_tile_range_iso(origin, tile_size, grid, viewport);

    for gy in 0..grid.y {
        for gx in 0..grid.x {
            let centre = origin
                + Vec2::new(
                    (gx as f32 - gy as f32) * tile_size.x * 0.5,
                    -(gx as f32 + gy as f32) * tile_size.y * 0.5,
                );
            let half = tile_size * 0.5;
            let aabb = Rect::from_min_max((centre - half).to_script(), (centre + half).to_script());
            if aabb.intersects_open(viewport) {
                assert!(
                    gx >= range.min_x && gx < range.max_x && gy >= range.min_y && gy < range.max_y,
                    "intersecting cell ({gx},{gy}) missing from range {range:?}"
                );
            }
        }
    }
}

proptest! {
    /// The visible range contains exactly the set of tiles whose world
    /// AABB intersects the viewport. Verified by enumerating all cells of
    /// a small grid and comparing the direct intersection set against
    /// `visible_tile_range`.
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
        let viewport = Rect::from_min_max(
            Vector2::new(view_min_x, view_min_y),
            Vector2::new(view_min_x + view_w, view_min_y + view_h),
        );

        let range = visible_tile_range(origin, tile_size, grid, viewport);

        // Brute-force expected set: every cell whose world AABB
        // intersects the viewport.
        let mut expected = std::collections::BTreeSet::new();
        for cy in 0..grid_h {
            for cx in 0..grid_w {
                let aabb = cell_world_rect(origin, tile_size, cx, cy);
                if aabb.intersects_open(viewport) {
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
        // half-open intersection test in `Rect`, so equality must hold.
        prop_assert_eq!(actual, expected);
    }
}

#[test]
fn iso_visible_range_subtracts_tilemap_origin_from_all_viewport_corners() {
    let origin = Vec2::new(100.0, 100.0);
    let viewport = Rect::from_min_max(Vector2::new(102.9, 98.4), Vector2::new(103.1, 98.6));
    let range = visible_tile_range_iso(origin, Vec2::new(2.0, 1.0), UVec2::new(4, 4), viewport);

    assert!(range.min_x > 0, "translated iso range must cull column 0: {range:?}");
    assert!(range.min_x <= 3 && 3 < range.max_x && range.min_y == 0);
}
