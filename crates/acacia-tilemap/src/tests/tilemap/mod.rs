use super::*;
use acacia_core::{AssetId, Vector2Int};
use glam::Vec2;

fn tile_data_handle() -> Handle<TileData2D> {
    Handle::<TileData2D>::new(AssetId::new())
}

fn tileset_handle() -> Handle<Tileset2D> {
    Handle::<Tileset2D>::new(AssetId::new())
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(w, h))
}

fn tilemap(bounds: RectInt) -> Tilemap2D {
    Tilemap2D::default()
        .with_tileset_handle(tileset_handle())
        .with_tile_data_handle(tile_data_handle())
        .with_cell_bounds(bounds)
        .unwrap()
}

#[test]
fn empty_constructor_fills_with_empty_cells() {
    let m = tilemap(rect(0, 0, 3, 2));
    assert_eq!(m.cell_bounds(), rect(0, 0, 3, 2));
    assert_eq!(m.tiles().len(), 6);
    assert!(m.tiles().iter().all(|t| t.is_empty()));
}

#[test]
fn empty_constructor_defaults_to_orthogonal_projection() {
    let m = tilemap(rect(0, 0, 2, 2));
    assert_eq!(m.projection(), TilemapProjection::Orthogonal);
}

#[test]
fn with_projection_overrides_default() {
    let m = tilemap(rect(0, 0, 2, 2)).with_projection(TilemapProjection::Isometric);
    assert_eq!(m.projection(), TilemapProjection::Isometric);
}

#[test]
fn empty_bounds_hold_no_cells_and_report_empty() {
    let m = tilemap(RectInt::default());
    assert_eq!(m.cell_count(), 0);
    assert!(m.is_empty());
    assert!(m.tiles().is_empty());
}

#[test]
fn bounds_with_one_zero_axis_are_empty() {
    let m = tilemap(rect(0, 0, 0, 32));
    assert!(m.is_empty());
    assert_eq!(m.cell_count(), 0);
}

#[test]
fn a_default_tilemap_names_no_asset_and_holds_no_cell() {
    let map = Tilemap2D::default();
    assert!(map.tileset().id() == AssetId::NIL && map.tile_data().id() == AssetId::NIL);
    assert!(map.is_empty());
    assert_eq!(map.projection(), TilemapProjection::Orthogonal);
    assert_eq!(map.color(), Color::WHITE);
    assert!(map.tint_palette().is_empty());
}

#[test]
fn cells_and_bounds_build_a_tilemap() {
    let data = TileData2D::new(rect(1, 2, 2, 1), vec![TileCell2D::new(3), TileCell2D::EMPTY]).unwrap();
    let map = Tilemap2D::default().with_cells(data.clone());
    assert_eq!(map.cell_bounds(), data.cell_bounds());
    assert_eq!(map.tiles(), data.tiles());

    let empty = Tilemap2D::default().with_cell_bounds(rect(-1, 0, 2, 2)).unwrap();
    assert_eq!(empty.cell_bounds(), rect(-1, 0, 2, 2));
    assert_eq!(empty.tiles(), [TileCell2D::EMPTY; 4]);
}

#[test]
fn linear_index_is_row_major_from_the_bounds_min() {
    let m = tilemap(rect(0, 0, 4, 3));
    assert_eq!(m.linear_index(IVec2::new(0, 0)), Some(0));
    assert_eq!(m.linear_index(IVec2::new(3, 0)), Some(3));
    assert_eq!(m.linear_index(IVec2::new(0, 1)), Some(4));
    assert_eq!(m.linear_index(IVec2::new(3, 2)), Some(11));
    assert_eq!(m.linear_index(IVec2::new(4, 0)), None);
    assert_eq!(m.linear_index(IVec2::new(0, 3)), None);

    let shifted = tilemap(rect(-2, 5, 4, 3));
    assert_eq!(shifted.linear_index(IVec2::new(-2, 5)), Some(0));
    assert_eq!(shifted.linear_index(IVec2::new(1, 7)), Some(11));
    assert_eq!(shifted.linear_index(IVec2::new(0, 0)), None);
}

#[test]
fn set_tile_in_bounds_succeeds_and_reads_back() {
    let mut m = tilemap(rect(0, 0, 4, 3));
    let before = m.content_revision();
    let transformed = TileCell2D::transformed(7, true, false, true);
    m.set_tile(Vector2Int::new(2, 1), transformed).expect("in-bounds set");
    assert_eq!(m.get_tile(Vector2Int::new(2, 1)), transformed);
    assert_eq!(m.cell_bounds(), rect(0, 0, 4, 3));
    assert!(m.content_revision() > before);
    // Sibling cell still empty.
    assert!(m.get_tile(Vector2Int::new(2, 2)).is_empty());
}

#[test]
fn unchanged_tile_write_does_not_bump_revision() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let before = m.content_revision();
    m.set_tile(Vector2Int::new(1, 1), TileCell2D::EMPTY)
        .expect("in-bounds set");
    assert_eq!(m.content_revision(), before);
}

#[test]
fn cells_outside_the_bounds_read_empty() {
    let mut m = tilemap(rect(0, 0, 4, 3));
    m.set_tile(Vector2Int::new(0, 0), TileCell2D::new(1)).unwrap();
    assert_eq!(m.linear_index(IVec2::new(-1, 0)), None);
    assert!(m.get_tile(Vector2Int::new(-1, -1)).is_empty());
    assert!(m.get_tile(Vector2Int::new(4, 0)).is_empty());
    assert!(m.get_tile(Vector2Int::new(i32::MIN, i32::MAX)).is_empty());
}

#[test]
fn setting_a_tile_outside_the_bounds_grows_them() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    m.set_tile(Vector2Int::new(1, 1), TileCell2D::new(3)).unwrap();
    let before = m.content_revision();

    m.set_tile(Vector2Int::new(-2, 4), TileCell2D::new(5))
        .expect("growing to a negative cell");

    assert_eq!(m.cell_bounds(), rect(-2, 0, 4, 5));
    assert_eq!(m.tiles().len(), 20);
    assert_eq!(m.get_tile(Vector2Int::new(-2, 4)), TileCell2D::new(5));
    assert_eq!(m.get_tile(Vector2Int::new(1, 1)), TileCell2D::new(3));
    assert_eq!(
        m.tiles().iter().filter(|t| !t.is_empty()).count(),
        2,
        "growth adds empty cells only"
    );
    assert!(m.content_revision() > before);
}

#[test]
fn an_empty_tilemap_grows_to_the_first_tile() {
    let mut m = tilemap(RectInt::default());
    m.set_tile(Vector2Int::new(7, -3), TileCell2D::new(1)).unwrap();
    assert_eq!(m.cell_bounds(), rect(7, -3, 1, 1));
    assert_eq!(m.tiles(), [TileCell2D::new(1)]);
}

#[test]
fn clearing_a_cell_outside_the_bounds_changes_nothing() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let before = m.content_revision();
    m.set_tile(Vector2Int::new(9, 9), TileCell2D::EMPTY).unwrap();
    assert_eq!(m.cell_bounds(), rect(0, 0, 2, 2));
    assert_eq!(m.content_revision(), before);
}

#[test]
fn growth_past_i32_is_refused_and_leaves_the_tilemap_alone() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let before = m.content_revision();
    let err = m
        .set_tile(Vector2Int::new(i32::MAX, 0), TileCell2D::new(1))
        .expect_err("bounds ending past i32::MAX");
    assert_eq!(
        err,
        TilemapBoundsError2D::Overflow {
            bounds: rect(0, 0, 2, 2),
            cell: Vector2Int::new(i32::MAX, 0),
        }
    );
    assert_eq!(
        err.to_string(),
        "cell (2147483647, 0) is too far from tilemap bounds RectInt(0, 0, 2, 2) to grow them"
    );
    assert_eq!(m.cell_bounds(), rect(0, 0, 2, 2));
    assert_eq!(m.content_revision(), before);
}

#[test]
fn resize_bounds_keeps_the_overlap_and_drops_the_rest() {
    let mut m = tilemap(rect(0, 0, 3, 3));
    m.set_tile(Vector2Int::new(0, 0), TileCell2D::new(1)).unwrap();
    m.set_tile(Vector2Int::new(2, 2), TileCell2D::new(2)).unwrap();
    let before = m.content_revision();

    m.resize_bounds(rect(1, 1, 4, 2)).unwrap();

    assert_eq!(m.cell_bounds(), rect(1, 1, 4, 2));
    assert_eq!(m.tiles().len(), 8);
    assert!(m.get_tile(Vector2Int::new(0, 0)).is_empty(), "dropped with its cell");
    assert_eq!(m.get_tile(Vector2Int::new(2, 2)), TileCell2D::new(2));
    assert!(m.content_revision() > before);

    let after = m.content_revision();
    m.resize_bounds(rect(1, 1, 4, 2)).unwrap();
    assert_eq!(m.content_revision(), after, "same bounds change nothing");

    m.resize_bounds(RectInt::default()).unwrap();
    assert!(m.is_empty());
    assert!(m.tiles().is_empty());
}

#[test]
fn compress_bounds_shrinks_to_the_cells_that_hold_tiles() {
    let mut m = tilemap(rect(-2, -2, 6, 5));
    m.set_tile(Vector2Int::new(-1, 0), TileCell2D::new(1)).unwrap();
    m.set_tile(Vector2Int::new(2, 1), TileCell2D::new(2)).unwrap();
    let before = m.content_revision();

    m.compress_bounds().unwrap();

    assert_eq!(m.cell_bounds(), rect(-1, 0, 4, 2));
    assert_eq!(m.tiles().len(), 8);
    assert_eq!(m.get_tile(Vector2Int::new(-1, 0)), TileCell2D::new(1));
    assert_eq!(m.get_tile(Vector2Int::new(2, 1)), TileCell2D::new(2));
    assert!(m.content_revision() > before);

    let after = m.content_revision();
    m.compress_bounds().unwrap();
    assert_eq!(m.content_revision(), after, "compressed bounds stay put");
}

#[test]
fn compress_bounds_without_tiles_is_empty_at_the_origin() {
    let mut m = tilemap(rect(3, 3, 2, 2));
    m.compress_bounds().unwrap();
    assert_eq!(m.cell_bounds(), RectInt::default());
    assert!(m.tiles().is_empty());
}

#[test]
fn apply_tile_data_replaces_bounds_and_tiles() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let data = TileData2D::new(
        rect(-1, 3, 2, 2),
        vec![
            TileCell2D::new(0),
            TileCell2D::EMPTY,
            TileCell2D::new(1),
            TileCell2D::new(2),
        ],
    )
    .unwrap();
    let before = m.content_revision();
    m.replace_tile_data(&data);
    assert_eq!(m.cell_bounds(), data.cell_bounds());
    assert_eq!(m.tiles(), data.tiles());
    assert_eq!(m.get_tile(Vector2Int::new(0, 4)), TileCell2D::new(2));
    assert!(m.content_revision() > before);
    let after = m.content_revision();
    m.replace_tile_data(&data);
    assert_eq!(m.content_revision(), after);
}

#[test]
fn selecting_an_animation_frame_replaces_the_handle_and_clears_the_cells() {
    let first = tile_data_handle();
    let mut m = Tilemap2D::default()
        .with_tileset_handle(tileset_handle())
        .with_tile_data_handle(first)
        .with_cells(TileData2D::new(rect(0, 0, 2, 2), vec![TileCell2D::new(4); 4]).unwrap());
    let next = tile_data_handle();
    let next_id = next.id();
    m.set_tile_data_frame(next);
    assert_eq!(m.tile_data().id(), next_id);
    assert_eq!(m.cell_bounds(), RectInt::default());
    assert!(m.tiles().is_empty());
}

/// A tileset of `tile_size`-pixel tiles, read for its tile size alone.
fn tiles_of(tile_size: glam::UVec2) -> Tileset2D {
    crate::engine::tilemap2d::new_tileset_2d(Handle::new(AssetId::new()), tile_size, Vec::new())
}

/// A tilemap with `projection` and the stagger settings.
fn laid_out(
    projection: TilemapProjection,
    axis: TilemapStaggerAxis,
    index: TilemapStaggerIndex,
    hex_side_length: u32,
) -> Tilemap2D {
    tilemap(rect(0, 0, 1, 1))
        .with_projection(projection)
        .with_stagger_axis(axis)
        .with_stagger_index(index)
        .with_hex_side_length(hex_side_length)
}

#[test]
fn tile_to_local_round_trips_through_local_to_tile_on_every_projection() {
    let tileset = tiles_of(glam::UVec2::new(16, 8));
    for projection in [
        TilemapProjection::Orthogonal,
        TilemapProjection::Isometric,
        TilemapProjection::Staggered,
        TilemapProjection::Hexagonal,
    ] {
        for axis in [TilemapStaggerAxis::X, TilemapStaggerAxis::Y] {
            for index in [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even] {
                let m = laid_out(projection, axis, index, 4);
                for cell in [
                    IVec2::new(0, 0),
                    IVec2::new(7, 3),
                    IVec2::new(-4, 9),
                    IVec2::new(-1, -1),
                    IVec2::new(255, 255),
                ] {
                    let centre = m.tile_to_local(cell.to_script(), &tileset, 100.0);
                    let back = m.local_to_tile(centre, &tileset, 100.0);
                    assert_eq!(
                        back,
                        cell.to_script(),
                        "{projection:?} {axis:?} {index:?} round trip for {cell:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn orthogonal_cell_centre_offsets_from_min_corner_origin() {
    let tileset = tiles_of(glam::UVec2::new(2, 1));
    let m = tilemap(rect(0, 0, 1, 1));
    let c = m.tile_to_local(Vector2Int::new(0, 0), &tileset, 2.0);
    assert!((c.to_glam() - Vec2::new(0.5, 0.25)).abs().max_element() < 1e-6);
    let c = m.tile_to_local(Vector2Int::new(2, 1), &tileset, 2.0);
    assert!((c.to_glam() - Vec2::new(2.5, 0.75)).abs().max_element() < 1e-6);
}

#[test]
fn isometric_cell_centre_matches_renderer_formula() {
    // Mirrors the frame_prep/shader cases: tile_world_size (1, 0.5),
    // centre = ((gx-gy)*0.5, -(gx+gy)*0.25).
    let tileset = tiles_of(glam::UVec2::new(2, 1));
    let m = tilemap(rect(0, 0, 1, 1)).with_projection(TilemapProjection::Isometric);
    let cases = [
        (IVec2::new(0, 0), Vec2::new(0.0, 0.0)),
        (IVec2::new(1, 0), Vec2::new(0.5, -0.25)),
        (IVec2::new(0, 1), Vec2::new(-0.5, -0.25)),
        (IVec2::new(2, 1), Vec2::new(0.5, -0.75)),
    ];
    for (cell, expected) in cases {
        let c = m.tile_to_local(cell.to_script(), &tileset, 2.0);
        assert!(
            (c.to_glam() - expected).abs().max_element() < 1e-6,
            "iso centre for {cell:?} = {c:?}, expected {expected:?}"
        );
    }
}

#[test]
fn hexagonal_cell_centres_read_the_hex_side_in_tileset_pixels() {
    // 32x48 px pointy hexagons with a 16 px side at 16 px per unit: rows
    // step (48 + 16) / 2 = 32 px down, odd rows shift 16 px right.
    let tileset = tiles_of(glam::UVec2::new(32, 48));
    let m = laid_out(
        TilemapProjection::Hexagonal,
        TilemapStaggerAxis::Y,
        TilemapStaggerIndex::Odd,
        16,
    );
    let c = m.tile_to_local(Vector2Int::new(1, 1), &tileset, 16.0);
    assert!((c.to_glam() - Vec2::new(3.0, -2.0)).abs().max_element() < 1e-6, "{c:?}");
}

#[test]
fn orthogonal_cells_own_their_min_edges() {
    let tileset = tiles_of(glam::UVec2::ONE);
    let m = tilemap(rect(0, 0, 1, 1));
    // A point exactly on cell (1, 1)'s min corner belongs to (1, 1).
    assert_eq!(
        m.local_to_tile(Vector2::new(1.0, 1.0), &tileset, 1.0),
        Vector2Int::new(1, 1)
    );
    // Just below it belongs to (0, 0).
    assert_eq!(
        m.local_to_tile(Vector2::new(0.999, 0.999), &tileset, 1.0),
        Vector2Int::new(0, 0)
    );
    // Negative side: (-0.001, -0.001) is inside cell (-1, -1).
    assert_eq!(
        m.local_to_tile(Vector2::new(-0.001, -0.001), &tileset, 1.0),
        Vector2Int::new(-1, -1)
    );
}

#[test]
fn isometric_cell_from_local_picks_the_containing_diamond() {
    let tileset = tiles_of(glam::UVec2::new(2, 1));
    let m = tilemap(rect(0, 0, 1, 1)).with_projection(TilemapProjection::Isometric);
    let tws = Vec2::new(1.0, 0.5);
    // Slightly inside cell (1, 0)'s diamond, off-centre toward (0, 0).
    let near_edge = acacia_tilemap_core::iso_grid_to_local(Vec2::new(0.6, 0.0), tws);
    assert_eq!(
        m.local_to_tile(near_edge.to_script(), &tileset, 2.0),
        Vector2Int::new(1, 0)
    );
    let near_origin = acacia_tilemap_core::iso_grid_to_local(Vec2::new(0.4, 0.0), tws);
    assert_eq!(
        m.local_to_tile(near_origin.to_script(), &tileset, 2.0),
        Vector2Int::new(0, 0)
    );
}

#[test]
fn neighbors_count_four_sides_and_four_corners_or_six_hexagon_sides() {
    let cell = IVec2::new(2, 3);
    for (projection, count) in [
        (TilemapProjection::Orthogonal, 8),
        (TilemapProjection::Isometric, 8),
        (TilemapProjection::Staggered, 8),
        (TilemapProjection::Hexagonal, 6),
    ] {
        let m = tilemap(rect(0, 0, 1, 1)).with_projection(projection);
        let around: Vec<IVec2> = m.neighbors(cell.to_script()).map(ToGlam::to_glam).collect();
        assert_eq!(around.len(), count, "{projection:?}");
        assert!(!around.contains(&cell), "{projection:?}");
    }
    let hex = laid_out(
        TilemapProjection::Hexagonal,
        TilemapStaggerAxis::X,
        TilemapStaggerIndex::Even,
        0,
    );
    // Column 2 shifts down on an even-indexed map, so its right-hand
    // neighbours are rows 3 and 4 of column 3.
    assert_eq!(
        hex.neighbors(cell.to_script()).collect::<Vec<_>>(),
        [(3, 3), (2, 2), (1, 3), (1, 4), (2, 4), (3, 4)]
            .map(IVec2::from)
            .to_script()
    );
}

#[test]
fn stagger_settings_default_to_tiled_and_bump_the_revision_when_they_change() {
    let mut m = tilemap(rect(0, 0, 1, 1));
    assert_eq!(m.stagger_axis(), TilemapStaggerAxis::Y);
    assert_eq!(m.stagger_index(), TilemapStaggerIndex::Odd);
    assert_eq!(m.hex_side_length(), 0);

    let revision = m.content_revision();
    m.set_stagger_axis(TilemapStaggerAxis::Y);
    m.set_stagger_index(TilemapStaggerIndex::Odd);
    m.set_hex_side_length(0);
    assert_eq!(m.content_revision(), revision, "unchanged settings keep the revision");

    m.set_stagger_axis(TilemapStaggerAxis::X);
    assert_ne!(m.content_revision(), revision);
    let revision = m.content_revision();
    m.set_stagger_index(TilemapStaggerIndex::Even);
    assert_ne!(m.content_revision(), revision);
    let revision = m.content_revision();
    m.set_hex_side_length(12);
    assert_ne!(m.content_revision(), revision);
    assert_eq!(m.stagger_axis(), TilemapStaggerAxis::X);
    assert_eq!(m.stagger_index(), TilemapStaggerIndex::Even);
    assert_eq!(m.hex_side_length(), 12);
}
