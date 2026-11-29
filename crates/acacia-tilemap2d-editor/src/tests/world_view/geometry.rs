use super::*;

// --- Pure-math `world_to_cell` round-trip + diamond hit-test --------------
// These exercise the shared mapping helper directly (no renderer/camera),
// covering both projections, negative origins, and fractional cell sizes.

/// Forward iso placement (`origin + ((gx − gy)·tw/2, −(gx + gy)·th/2)`),
/// matching the tilemap shader. Delegates to the shared production placement
/// helper so the test exercises the same math the renderer uses, then
/// round-trips cell → centre → cell.
fn iso_center(origin: Vec2, tw: f32, th: f32, gx: i32, gy: i32) -> Vec2 {
    origin
        + acacia_tilemap::Projection::Isometric
            .cell_centre_local(glam::IVec2::new(gx, gy), Vec2::new(tw, th))
}

/// Cell bounds of a `size` grid whose min cell is cell `(0, 0)`.
fn grid(size: glam::UVec2) -> acacia_tilemap::RectInt {
    acacia_tilemap::RectInt::new(glam::IVec2::ZERO, size.as_ivec2())
}

#[test]
fn world_to_cell_orthogonal_round_trips_every_cell_center() {
    // ppu 50, 16px tiles -> tw = th = 0.32. Origin offset and a 5x3 grid.
    let origin = Vec2::new(-1.5, 2.25);
    let size = glam::UVec2::new(5, 3);
    let tile_px = glam::UVec2::splat(16);
    let ppu = 50.0;
    let tw = 16.0 / ppu; // 0.32
    for gy in 0..size.y {
        for gx in 0..size.x {
            // Ortho cell (gx, gy) min corner + half-cell = its centre.
            let centre = origin + Vec2::new((gx as f32 + 0.5) * tw, (gy as f32 + 0.5) * tw);
            assert_eq!(
                world_to_cell(
                    centre,
                    origin,
                    grid(size),
                    tile_px,
                    ppu,
                    acacia_tilemap::Projection::Orthogonal,
                ),
                Some(glam::UVec2::new(gx, gy).as_ivec2()),
                "ortho centre of ({gx},{gy}) must map back to ({gx},{gy})"
            );
        }
    }
}

#[test]
fn world_to_cell_orthogonal_rejects_below_left_and_out_of_bounds() {
    let origin = Vec2::ZERO;
    let size = glam::UVec2::splat(4);
    let tile_px = glam::UVec2::splat(16);
    let ppu = 100.0;
    let p = acacia_tilemap::Projection::Orthogonal;
    // Below/left of origin: must be None, never a wrapped u32 cell.
    assert_eq!(
        world_to_cell(Vec2::new(-0.01, 0.05), origin, grid(size), tile_px, ppu, p),
        None
    );
    assert_eq!(
        world_to_cell(Vec2::new(0.05, -0.01), origin, grid(size), tile_px, ppu, p),
        None
    );
    // Past the far edge (grid spans [0, 0.64)).
    assert_eq!(
        world_to_cell(Vec2::splat(0.70), origin, grid(size), tile_px, ppu, p),
        None
    );
    // In-bounds sanity.
    assert_eq!(
        world_to_cell(Vec2::splat(0.08), origin, grid(size), tile_px, ppu, p),
        Some(glam::IVec2::new(0, 0))
    );
}

#[test]
fn world_to_cell_isometric_round_trips_every_cell_center() {
    // Fractional, non-square tiles: tw = 0.5, th = 0.25 (32x16 px @ ppu 64).
    // Negative origin to exercise sign handling.
    let origin = Vec2::new(-0.75, 0.5);
    let size = glam::UVec2::new(6, 4);
    let tile_px = glam::UVec2::new(32, 16);
    let ppu = 64.0;
    let tw = 32.0 / ppu; // 0.5
    let th = 16.0 / ppu; // 0.25
    let proj = acacia_tilemap::Projection::Isometric;
    for gy in 0..size.y {
        for gx in 0..size.x {
            let centre = iso_center(origin, tw, th, gx as i32, gy as i32);
            assert_eq!(
                world_to_cell(centre, origin, grid(size), tile_px, ppu, proj),
                Some(glam::UVec2::new(gx, gy).as_ivec2()),
                "iso centre of ({gx},{gy}) must round-trip to ({gx},{gy})"
            );
        }
    }
}

#[test]
fn world_to_cell_isometric_resolves_just_inside_each_diamond_edge() {
    // tw = 1.0, th = 0.5 (16x8 px @ ppu 16). A diamond's four EDGES each
    // border exactly one neighbour cell; their midpoints (relative to the
    // cell centre) and the neighbour each crosses into are (with iso rows
    // growing toward the viewer, i.e. centre Y = −(gx+gy)·th/2):
    //   upper-right edge mid (+tw/4, +th/4) -> (gx,   gy-1)
    //   upper-left  edge mid (-tw/4, +th/4) -> (gx-1, gy)
    //   lower-right edge mid (+tw/4, -th/4) -> (gx+1, gy)
    //   lower-left  edge mid (-tw/4, -th/4) -> (gx,   gy+1)
    // A point 99% of the way to the edge midpoint stays on the cell; 101%
    // crosses into that single neighbour.
    let origin = Vec2::new(0.3, -0.2);
    let size = glam::UVec2::splat(5);
    let tile_px = glam::UVec2::new(16, 8);
    let ppu = 16.0;
    let tw = 1.0;
    let th = 0.5;
    let proj = acacia_tilemap::Projection::Isometric;
    let (gx, gy) = (2, 2);
    let centre = iso_center(origin, tw, th, gx, gy);
    let cases = [
        (Vec2::new(tw * 0.25, th * 0.25), glam::IVec2::new(2, 1)),
        (Vec2::new(-tw * 0.25, th * 0.25), glam::IVec2::new(1, 2)),
        (Vec2::new(tw * 0.25, -th * 0.25), glam::IVec2::new(3, 2)),
        (Vec2::new(-tw * 0.25, -th * 0.25), glam::IVec2::new(2, 3)),
    ];
    for (edge_mid, neighbour) in cases {
        let just_inside = centre + edge_mid * 0.99;
        assert_eq!(
            world_to_cell(just_inside, origin, grid(size), tile_px, ppu, proj),
            Some(glam::IVec2::new(gx, gy)),
            "99% toward edge mid {edge_mid:?} stays on ({gx},{gy})"
        );
        let just_outside = centre + edge_mid * 1.01;
        assert_eq!(
            world_to_cell(just_outside, origin, grid(size), tile_px, ppu, proj),
            Some(neighbour),
            "101% toward edge mid {edge_mid:?} crosses into {neighbour:?}"
        );
    }
}

#[test]
fn world_to_cell_isometric_bbox_neighbor_regression_each_diagonal() {
    // The exact failure the rectangular/AABB code got wrong: a point that
    // lies inside cell C's diamond but inside a DIFFERENT cell's
    // axis-aligned bounding box. For each of the four diagonal bbox
    // neighbours of an interior cell, pick a point that is closer to C's
    // centre than to the neighbour's (so the correct iso answer is C) yet
    // sits in the overlap region the AABB test would have mis-assigned.
    //
    // tw = th = 1.0 so the diamond is a unit square rotated 45°. The
    // bbox of cell C (the rendered quad) is [-0.5, 0.5]^2 about C's centre.
    // A point like (0.3, 0.3) is inside C's bbox but its iso coords are
    // gx_c = 0.3-0.3 = 0, gy_c = -0.3-0.3 = -0.6 -> rounds to (gx, gy-1):
    // the bbox neighbour. The point closer in (0.2, 0.2) -> gy_c = -0.4 ->
    // rounds to C. We assert the boundary resolves to the lattice answer,
    // not the bbox answer.
    let origin = Vec2::new(-2.0, 1.0);
    let size = glam::UVec2::splat(6);
    let tile_px = glam::UVec2::splat(10);
    let ppu = 10.0; // tw = th = 1.0
    let tw = 1.0;
    let th = 1.0;
    let proj = acacia_tilemap::Projection::Isometric;
    let (gx, gy) = (3, 3);
    let centre = iso_center(origin, tw, th, gx, gy);

    // Four diagonal offsets within C's [-0.5,0.5]^2 bbox. Each is closer to
    // C than to the diamond-adjacent cell, so the lattice answer is C —
    // even though the offset shares C's bounding box with a neighbour the
    // AABB code could have returned.
    let diagonals = [
        Vec2::new(0.2, 0.2),   // toward bbox neighbour (gx, gy-1)
        Vec2::new(-0.2, 0.2),  // toward (gx-1, gy)
        Vec2::new(0.2, -0.2),  // toward (gx+1, gy)
        Vec2::new(-0.2, -0.2), // toward (gx, gy+1)
    ];
    for d in diagonals {
        assert_eq!(
            world_to_cell(centre + d, origin, grid(size), tile_px, ppu, proj),
            Some(glam::IVec2::new(gx, gy)),
            "diagonal offset {d:?} inside C's bbox must still resolve to C ({gx},{gy})"
        );
    }

    // And the matching far-diagonal points (just past the diamond edge)
    // resolve to the diamond neighbour, confirming the boundary is the
    // diamond, not the bbox.
    let edge_cases = [
        (Vec2::new(0.35, 0.35), glam::IVec2::new(gx, gy - 1)),
        (Vec2::new(-0.35, 0.35), glam::IVec2::new(gx - 1, gy)),
        (Vec2::new(0.35, -0.35), glam::IVec2::new(gx + 1, gy)),
        (Vec2::new(-0.35, -0.35), glam::IVec2::new(gx, gy + 1)),
    ];
    for (d, expected) in edge_cases {
        assert_eq!(
            world_to_cell(centre + d, origin, grid(size), tile_px, ppu, proj),
            Some(expected),
            "offset {d:?} past C's diamond edge resolves to diamond neighbour {expected:?}"
        );
    }
}

#[test]
fn world_to_cell_isometric_out_of_bounds_returns_none() {
    let origin = Vec2::ZERO;
    let size = glam::UVec2::splat(3);
    let tile_px = glam::UVec2::splat(16);
    let ppu = 16.0; // tw = th = 1.0
    let proj = acacia_tilemap::Projection::Isometric;
    // Cell (0,0) centre is at origin. A point far to the left maps to a
    // negative gx and/or gy -> None, never a wrapped cell.
    assert_eq!(
        world_to_cell(Vec2::new(-5.0, 0.0), origin, grid(size), tile_px, ppu, proj),
        None
    );
    // Far up-world (+Y, away from the viewer) -> both gx, gy negative -> None.
    assert_eq!(
        world_to_cell(Vec2::new(0.0, 10.0), origin, grid(size), tile_px, ppu, proj),
        None
    );
    // The origin cell still resolves.
    assert_eq!(
        world_to_cell(origin, origin, grid(size), tile_px, ppu, proj),
        Some(glam::IVec2::new(0, 0))
    );
}

#[test]
fn world_to_cell_degenerate_inputs_return_none() {
    let origin = Vec2::ZERO;
    let tile_px = glam::UVec2::splat(16);
    for proj in [
        acacia_tilemap::Projection::Orthogonal,
        acacia_tilemap::Projection::Isometric,
    ] {
        // Empty bounds.
        assert_eq!(
            world_to_cell(
                Vec2::ZERO,
                origin,
                acacia_tilemap::RectInt::default(),
                tile_px,
                100.0,
                proj,
            ),
            None
        );
        // Zero tile size.
        assert_eq!(
            world_to_cell(
                Vec2::ZERO,
                origin,
                grid(glam::UVec2::splat(4)),
                glam::UVec2::ZERO,
                100.0,
                proj,
            ),
            None
        );
    }
}

#[test]
fn world_to_cell_resolves_signed_cells_of_bounds_below_cell_zero() {
    // Bounds whose min cell lies below cell (0, 0): every cell maps back to
    // its signed coordinate, and the cells just past either edge are outside.
    let origin = Vec2::new(0.4, -0.3);
    let bounds = acacia_tilemap::RectInt::new(glam::IVec2::new(-3, -2), glam::IVec2::new(4, 3));
    let tile_px = glam::UVec2::splat(16);
    let ppu = 16.0; // tw = th = 1.0
    let tile = Vec2::ONE;
    for proj in [
        acacia_tilemap::Projection::Orthogonal,
        acacia_tilemap::Projection::Isometric,
    ] {
        for cell in bounds.cells() {
            let centre = origin + proj.cell_centre_local(cell, tile);
            assert_eq!(
                world_to_cell(centre, origin, bounds, tile_px, ppu, proj),
                Some(cell),
                "{proj:?} centre of {cell} must map back to {cell}"
            );
        }
        for outside in [bounds.max() - glam::IVec2::Y, bounds.min() - glam::IVec2::X] {
            let centre = origin + proj.cell_centre_local(outside, tile);
            assert_eq!(
                world_to_cell(centre, origin, bounds, tile_px, ppu, proj),
                None,
                "{proj:?} cell {outside} lies outside {bounds}"
            );
        }
    }
}

#[test]
fn tile_geometry_is_split_from_picker_orchestration() {
    let picking_src = include_str!("../../world_view/picking.rs");
    let geometry_src = include_str!("../../world_view/geometry.rs");

    assert!(
        !picking_src.contains("pub(super) fn world_to_cell("),
        "2D picker orchestration must not own tilemap world-to-cell geometry"
    );
    assert!(
        geometry_src.contains("pub(super) fn world_to_cell("),
        "2D picking geometry module must own tilemap world-to-cell geometry"
    );
}
