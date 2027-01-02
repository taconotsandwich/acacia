use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, RectInt, Vector2Int};
use acacia_loader::Handle;
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use acacia_tilemap::engine::tilemap2d::new_tileset_2d;
use acacia_tilemap::{TileCell2D, TileData2D, TilemapProjection};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use glam::UVec2;

use super::*;

// `world_to_cell` round trips and edge cases, through the tilemap's own
// cell math with no renderer or camera, on every projection, with negative
// origins and fractional cell sizes.

const PROJECTIONS: [TilemapProjection; 4] = [
    TilemapProjection::Orthogonal,
    TilemapProjection::Isometric,
    TilemapProjection::Staggered,
    TilemapProjection::Hexagonal,
];

/// A tileset of `tile_px` tiles and no tile definitions.
fn tiles(tile_px: UVec2) -> Tileset2D {
    new_tileset_2d(Handle::new(AssetId::new()), tile_px, Vec::new())
}

/// An empty tilemap of `projection` spanning `bounds`.
fn layer(bounds: RectInt, projection: TilemapProjection) -> Tilemap2D {
    let cells = vec![TileCell2D::EMPTY; bounds.cell_count()];
    Tilemap2D::default()
        .with_tileset_handle(Handle::new(AssetId::new()))
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(TileData2D::new(bounds, cells).expect("one cell per bounds cell"))
        .with_projection(projection)
}

/// Cell bounds of a `size` grid whose min cell is cell `(0, 0)`.
fn grid(size: UVec2) -> RectInt {
    RectInt::new(Vector2Int::ZERO, size.as_ivec2().to_script())
}

/// The world centre of `cell` with the tilemap at `origin`.
fn centre(origin: Vec2, tilemap: &Tilemap2D, tileset: &Tileset2D, ppu: f32, cell: IVec2) -> Vec2 {
    origin + tilemap.tile_to_local(cell.to_script(), tileset, ppu).to_glam()
}

#[test]
fn world_to_cell_round_trips_every_cell_centre_on_every_projection_and_stagger() {
    // Fractional, non-square tiles at a negative origin: 0.5 by 0.25 units.
    let origin = Vec2::new(-0.75, 0.5);
    let tileset = tiles(UVec2::new(32, 16));
    let ppu = 64.0;
    for projection in PROJECTIONS {
        for axis in [TilemapStaggerAxis::X, TilemapStaggerAxis::Y] {
            for index in [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even] {
                let tilemap = layer(grid(UVec2::new(6, 4)), projection)
                    .with_stagger_axis(axis)
                    .with_stagger_index(index)
                    .with_hex_side_length(8);
                for cell in tilemap.cell_bounds().cells() {
                    let point = centre(origin, &tilemap, &tileset, ppu, cell.to_glam());
                    assert_eq!(
                        world_to_cell(point, origin, &tilemap, &tileset, ppu),
                        Some(cell).to_glam(),
                        "{projection:?} {axis:?} {index:?} centre of {cell}"
                    );
                }
            }
        }
    }
}

#[test]
fn world_to_cell_orthogonal_rejects_below_left_and_out_of_bounds() {
    let origin = Vec2::ZERO;
    let tileset = tiles(UVec2::splat(16));
    let ppu = 100.0;
    let tilemap = layer(grid(UVec2::splat(4)), TilemapProjection::Orthogonal);
    // Below or left of the origin: none, never a wrapped cell.
    assert_eq!(
        world_to_cell(Vec2::new(-0.01, 0.05), origin, &tilemap, &tileset, ppu),
        None
    );
    assert_eq!(
        world_to_cell(Vec2::new(0.05, -0.01), origin, &tilemap, &tileset, ppu),
        None
    );
    // Past the far edge: the grid spans [0, 0.64).
    assert_eq!(world_to_cell(Vec2::splat(0.70), origin, &tilemap, &tileset, ppu), None);
    assert_eq!(
        world_to_cell(Vec2::splat(0.08), origin, &tilemap, &tileset, ppu),
        Some(IVec2::ZERO)
    );
}

#[test]
fn world_to_cell_isometric_resolves_just_inside_each_diamond_edge() {
    // 1 by 0.5 unit diamonds. Each edge borders one neighbour; its midpoint
    // relative to the centre, and the neighbour it crosses into, with iso
    // rows growing toward the viewer:
    //   upper-right (+tw/4, +th/4) -> (gx,   gy-1)
    //   upper-left  (-tw/4, +th/4) -> (gx-1, gy)
    //   lower-right (+tw/4, -th/4) -> (gx+1, gy)
    //   lower-left  (-tw/4, -th/4) -> (gx,   gy+1)
    // 99% of the way to the midpoint stays on the cell; 101% crosses.
    let origin = Vec2::new(0.3, -0.2);
    let tileset = tiles(UVec2::new(16, 8));
    let ppu = 16.0;
    let tilemap = layer(grid(UVec2::splat(5)), TilemapProjection::Isometric);
    let cell = IVec2::new(2, 2);
    let middle = centre(origin, &tilemap, &tileset, ppu, cell);
    let cases = [
        (Vec2::new(0.25, 0.125), IVec2::new(2, 1)),
        (Vec2::new(-0.25, 0.125), IVec2::new(1, 2)),
        (Vec2::new(0.25, -0.125), IVec2::new(3, 2)),
        (Vec2::new(-0.25, -0.125), IVec2::new(2, 3)),
    ];
    for (edge_mid, neighbour) in cases {
        assert_eq!(
            world_to_cell(middle + edge_mid * 0.99, origin, &tilemap, &tileset, ppu),
            Some(cell),
            "99% toward {edge_mid:?} stays on {cell}"
        );
        assert_eq!(
            world_to_cell(middle + edge_mid * 1.01, origin, &tilemap, &tileset, ppu),
            Some(neighbour),
            "101% toward {edge_mid:?} crosses into {neighbour}"
        );
    }
}

#[test]
fn world_to_cell_isometric_picks_the_diamond_not_its_bounding_box() {
    // Unit diamonds: a point inside cell C's bounding box but past its
    // diamond edge belongs to the diamond neighbour; one closer in stays C.
    let origin = Vec2::new(-2.0, 1.0);
    let tileset = tiles(UVec2::splat(10));
    let ppu = 10.0;
    let tilemap = layer(grid(UVec2::splat(6)), TilemapProjection::Isometric);
    let (gx, gy) = (3, 3);
    let middle = centre(origin, &tilemap, &tileset, ppu, IVec2::new(gx, gy));
    for offset in [
        Vec2::new(0.2, 0.2),
        Vec2::new(-0.2, 0.2),
        Vec2::new(0.2, -0.2),
        Vec2::new(-0.2, -0.2),
    ] {
        assert_eq!(
            world_to_cell(middle + offset, origin, &tilemap, &tileset, ppu),
            Some(IVec2::new(gx, gy)),
            "{offset:?} inside C's diamond"
        );
    }
    for (offset, expected) in [
        (Vec2::new(0.35, 0.35), IVec2::new(gx, gy - 1)),
        (Vec2::new(-0.35, 0.35), IVec2::new(gx - 1, gy)),
        (Vec2::new(0.35, -0.35), IVec2::new(gx + 1, gy)),
        (Vec2::new(-0.35, -0.35), IVec2::new(gx, gy + 1)),
    ] {
        assert_eq!(
            world_to_cell(middle + offset, origin, &tilemap, &tileset, ppu),
            Some(expected),
            "{offset:?} past C's diamond edge"
        );
    }
}

#[test]
fn world_to_cell_hexagonal_picks_the_hexagon_not_its_bounding_box() {
    // 32 by 32 px pointy hexagons with 16 px sides at 16 ppu: 2 units wide,
    // rows 1.5 apart, odd rows half a hexagon right. A point in the corner
    // of cell (0, 0)'s box below its slanted lower right side belongs to
    // row 1.
    let origin = Vec2::new(1.0, 2.0);
    let tileset = tiles(UVec2::splat(32));
    let ppu = 16.0;
    let tilemap = layer(grid(UVec2::splat(3)), TilemapProjection::Hexagonal).with_hex_side_length(16);
    let middle = centre(origin, &tilemap, &tileset, ppu, IVec2::ZERO);
    assert_eq!(
        world_to_cell(middle + Vec2::new(0.9, -0.4), origin, &tilemap, &tileset, ppu),
        Some(IVec2::ZERO)
    );
    assert_eq!(
        world_to_cell(middle + Vec2::new(0.9, -0.9), origin, &tilemap, &tileset, ppu),
        Some(IVec2::new(0, 1))
    );
    // Up-screen of row 0 lies outside the bounds.
    assert_eq!(
        world_to_cell(middle + Vec2::new(0.0, 1.2), origin, &tilemap, &tileset, ppu),
        None
    );
}

#[test]
fn world_to_cell_degenerate_inputs_return_none() {
    for projection in PROJECTIONS {
        let empty = layer(RectInt::default(), projection);
        assert_eq!(
            world_to_cell(Vec2::ZERO, Vec2::ZERO, &empty, &tiles(UVec2::splat(16)), 100.0),
            None
        );
        let tilemap = layer(grid(UVec2::splat(4)), projection);
        assert_eq!(
            world_to_cell(Vec2::ZERO, Vec2::ZERO, &tilemap, &tiles(UVec2::ZERO), 100.0),
            None
        );
        assert_eq!(
            world_to_cell(Vec2::ZERO, Vec2::ZERO, &tilemap, &tiles(UVec2::splat(16)), 0.0),
            None
        );
    }
}

#[test]
fn world_to_cell_resolves_signed_cells_of_bounds_below_cell_zero() {
    // Bounds whose min cell lies below cell (0, 0): every cell maps back to
    // its signed coordinate, and the cells just past either edge are outside.
    let origin = Vec2::new(0.4, -0.3);
    let bounds = RectInt::new(Vector2Int::new(-3, -2), Vector2Int::new(4, 3));
    let tileset = tiles(UVec2::splat(16));
    let ppu = 16.0;
    for projection in PROJECTIONS {
        let tilemap = layer(bounds, projection).with_hex_side_length(8);
        for cell in bounds.cells() {
            let point = centre(origin, &tilemap, &tileset, ppu, cell.to_glam());
            assert_eq!(
                world_to_cell(point, origin, &tilemap, &tileset, ppu),
                Some(cell).to_glam(),
                "{projection:?} centre of {cell}"
            );
        }
        for outside in [bounds.max().to_glam() - IVec2::Y, bounds.min().to_glam() - IVec2::X] {
            let point = centre(origin, &tilemap, &tileset, ppu, outside);
            assert_eq!(
                world_to_cell(point, origin, &tilemap, &tileset, ppu),
                None,
                "{projection:?} cell {outside} lies outside {bounds}"
            );
        }
    }
}

#[test]
fn grid_edges_outline_each_cell_the_view_reaches() {
    let tileset = tiles(UVec2::splat(32));
    let ppu = 16.0;
    let origin = Vec2::new(1.0, 2.0);
    let tilemap = layer(grid(UVec2::new(3, 2)), TilemapProjection::Hexagonal).with_hex_side_length(16);
    // A view over the whole map: six hexagons of six edges.
    let edges = grid_edges(origin, &tilemap, &tileset, ppu, [-10.0, -10.0, 10.0, 10.0]);
    assert_eq!(edges.len(), 36);
    let outline = tilemap_2d_tile_outline(&tilemap, IVec2::new(1, 1), &tileset, ppu);
    for (index, &corner) in outline.iter().enumerate() {
        let edge = (origin + corner, origin + outline[(index + 1) % outline.len()]);
        assert!(edges.contains(&edge), "{edge:?}");
    }
    // A view off the map reaches no cell.
    assert!(grid_edges(origin, &tilemap, &tileset, ppu, [50.0, 50.0, 60.0, 60.0]).is_empty());

    // A view over more cells than the overlay draws draws none.
    let wide = layer(grid(UVec2::splat(100)), TilemapProjection::Orthogonal);
    assert!(grid_edges(Vec2::ZERO, &wide, &tileset, ppu, [0.0, 0.0, 200.0, 200.0]).is_empty());
    let near = grid_edges(Vec2::ZERO, &wide, &tileset, ppu, [0.0, 0.0, 3.0, 3.0]);
    assert!(!near.is_empty() && near.len() <= MAX_GRID_CELLS * 4);
}
