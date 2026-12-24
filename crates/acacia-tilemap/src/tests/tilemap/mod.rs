use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;

fn tile_data_handle() -> Handle<TileData2D> {
    Handle::<TileData2D>::new(AssetId::new())
}

fn tileset_handle() -> Handle<Tileset2D> {
    Handle::<Tileset2D>::new(AssetId::new())
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn tilemap(bounds: RectInt) -> Tilemap2D {
    Tilemap2D::empty(
        tileset_handle(),
        tile_data_handle(),
        bounds,
        SortLayer::new(0),
        SortOrder::new(0),
    )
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
fn with_tiles_rejects_length_mismatch() {
    let err = Tilemap2D::with_tiles(
        tileset_handle(),
        tile_data_handle(),
        rect(0, 0, 4, 4),
        SortLayer::new(0),
        SortOrder::new(0),
        vec![TileCell2D::EMPTY; 10],
    )
    .expect_err("length mismatch must fail");
    assert_eq!(
        err,
        TileDataLenMismatch {
            expected: 16,
            actual: 10
        }
    );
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
    m.set_tile(IVec2::new(2, 1), transformed).expect("in-bounds set");
    assert_eq!(m.get_tile(IVec2::new(2, 1)), transformed);
    assert_eq!(m.cell_bounds(), rect(0, 0, 4, 3));
    assert!(m.content_revision() > before);
    // Sibling cell still empty.
    assert!(m.get_tile(IVec2::new(2, 2)).is_empty());
}

#[test]
fn unchanged_tile_write_does_not_bump_revision() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let before = m.content_revision();
    m.set_tile(IVec2::new(1, 1), TileCell2D::EMPTY).expect("in-bounds set");
    assert_eq!(m.content_revision(), before);
}

#[test]
fn cells_outside_the_bounds_read_empty() {
    let mut m = tilemap(rect(0, 0, 4, 3));
    m.set_tile(IVec2::new(0, 0), TileCell2D::new(1)).unwrap();
    assert_eq!(m.linear_index(IVec2::new(-1, 0)), None);
    assert!(m.get_tile(IVec2::new(-1, -1)).is_empty());
    assert!(m.get_tile(IVec2::new(4, 0)).is_empty());
    assert!(m.get_tile(IVec2::new(i32::MIN, i32::MAX)).is_empty());
}

#[test]
fn setting_a_tile_outside_the_bounds_grows_them() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    m.set_tile(IVec2::new(1, 1), TileCell2D::new(3)).unwrap();
    let before = m.content_revision();

    m.set_tile(IVec2::new(-2, 4), TileCell2D::new(5))
        .expect("growing to a negative cell");

    assert_eq!(m.cell_bounds(), rect(-2, 0, 4, 5));
    assert_eq!(m.tiles().len(), 20);
    assert_eq!(m.get_tile(IVec2::new(-2, 4)), TileCell2D::new(5));
    assert_eq!(m.get_tile(IVec2::new(1, 1)), TileCell2D::new(3));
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
    m.set_tile(IVec2::new(7, -3), TileCell2D::new(1)).unwrap();
    assert_eq!(m.cell_bounds(), rect(7, -3, 1, 1));
    assert_eq!(m.tiles(), [TileCell2D::new(1)]);
}

#[test]
fn clearing_a_cell_outside_the_bounds_changes_nothing() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let before = m.content_revision();
    m.set_tile(IVec2::new(9, 9), TileCell2D::EMPTY).unwrap();
    assert_eq!(m.cell_bounds(), rect(0, 0, 2, 2));
    assert_eq!(m.content_revision(), before);
}

#[test]
fn growth_past_i32_is_refused_and_leaves_the_tilemap_alone() {
    let mut m = tilemap(rect(0, 0, 2, 2));
    let before = m.content_revision();
    let err = m
        .set_tile(IVec2::new(i32::MAX, 0), TileCell2D::new(1))
        .expect_err("bounds ending past i32::MAX");
    assert_eq!(
        err,
        TilemapBoundsError2D::Overflow {
            bounds: rect(0, 0, 2, 2),
            cell: IVec2::new(i32::MAX, 0),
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
    m.set_tile(IVec2::new(0, 0), TileCell2D::new(1)).unwrap();
    m.set_tile(IVec2::new(2, 2), TileCell2D::new(2)).unwrap();
    let before = m.content_revision();

    m.resize_bounds(rect(1, 1, 4, 2)).unwrap();

    assert_eq!(m.cell_bounds(), rect(1, 1, 4, 2));
    assert_eq!(m.tiles().len(), 8);
    assert!(m.get_tile(IVec2::new(0, 0)).is_empty(), "dropped with its cell");
    assert_eq!(m.get_tile(IVec2::new(2, 2)), TileCell2D::new(2));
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
    m.set_tile(IVec2::new(-1, 0), TileCell2D::new(1)).unwrap();
    m.set_tile(IVec2::new(2, 1), TileCell2D::new(2)).unwrap();
    let before = m.content_revision();

    m.compress_bounds().unwrap();

    assert_eq!(m.cell_bounds(), rect(-1, 0, 4, 2));
    assert_eq!(m.tiles().len(), 8);
    assert_eq!(m.get_tile(IVec2::new(-1, 0)), TileCell2D::new(1));
    assert_eq!(m.get_tile(IVec2::new(2, 1)), TileCell2D::new(2));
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
    assert_eq!(m.get_tile(IVec2::new(0, 4)), TileCell2D::new(2));
    assert!(m.content_revision() > before);
    let after = m.content_revision();
    m.replace_tile_data(&data);
    assert_eq!(m.content_revision(), after);
}

#[test]
fn selecting_an_animation_frame_replaces_the_handle_and_clears_the_cells() {
    let first = tile_data_handle();
    let mut m = Tilemap2D::with_tiles(
        tileset_handle(),
        first,
        rect(0, 0, 2, 2),
        SortLayer::new(0),
        SortOrder::new(0),
        vec![TileCell2D::new(4); 4],
    )
    .unwrap();
    let next = tile_data_handle();
    let next_id = next.id();
    m.set_tile_data_frame(next);
    assert_eq!(m.tile_data().id(), next_id);
    assert_eq!(m.cell_bounds(), RectInt::default());
    assert!(m.tiles().is_empty());
}

#[test]
fn iso_local_to_grid_inverts_iso_grid_to_local() {
    let tws = Vec2::new(1.0, 0.5);
    for g in [
        Vec2::new(0.0, 0.0),
        Vec2::new(3.5, -1.25),
        Vec2::new(-2.0, 7.0),
        Vec2::new(0.5, 0.5),
    ] {
        let back = iso_local_to_grid(iso_grid_to_local(g, tws), tws);
        assert!(
            (back - g).abs().max_element() < 1e-5,
            "round trip for {g:?} gave {back:?}"
        );
    }
}

#[test]
fn cell_centre_round_trips_through_cell_from_local() {
    let tws = Vec2::new(0.16, 0.08);
    for projection in [TilemapProjection::Orthogonal, TilemapProjection::Isometric] {
        for cell in [
            IVec2::new(0, 0),
            IVec2::new(7, 3),
            IVec2::new(-4, 9),
            IVec2::new(-1, -1),
            IVec2::new(255, 255),
        ] {
            let centre = projection.cell_centre_local(cell, tws);
            let back = projection.cell_from_local(centre, tws);
            assert_eq!(back, cell, "{projection:?} round trip for {cell:?}");
        }
    }
}

#[test]
fn orthogonal_cell_centre_offsets_from_min_corner_origin() {
    let tws = Vec2::new(1.0, 0.5);
    let c = TilemapProjection::Orthogonal.cell_centre_local(IVec2::new(0, 0), tws);
    assert!((c - Vec2::new(0.5, 0.25)).abs().max_element() < 1e-6);
    let c = TilemapProjection::Orthogonal.cell_centre_local(IVec2::new(2, 1), tws);
    assert!((c - Vec2::new(2.5, 0.75)).abs().max_element() < 1e-6);
}

#[test]
fn isometric_cell_centre_matches_renderer_formula() {
    // Mirrors the frame_prep/shader cases: tile_world_size (1, 0.5),
    // centre = ((gx-gy)*0.5, -(gx+gy)*0.25).
    let tws = Vec2::new(1.0, 0.5);
    let cases = [
        (IVec2::new(0, 0), Vec2::new(0.0, 0.0)),
        (IVec2::new(1, 0), Vec2::new(0.5, -0.25)),
        (IVec2::new(0, 1), Vec2::new(-0.5, -0.25)),
        (IVec2::new(2, 1), Vec2::new(0.5, -0.75)),
    ];
    for (cell, expected) in cases {
        let c = TilemapProjection::Isometric.cell_centre_local(cell, tws);
        assert!(
            (c - expected).abs().max_element() < 1e-6,
            "iso centre for {cell:?} = {c:?}, expected {expected:?}"
        );
    }
}

#[test]
fn orthogonal_cells_own_their_min_edges() {
    let tws = Vec2::new(1.0, 1.0);
    // A point exactly on cell (1, 1)'s min corner belongs to (1, 1).
    assert_eq!(
        TilemapProjection::Orthogonal.cell_from_local(Vec2::new(1.0, 1.0), tws),
        IVec2::new(1, 1)
    );
    // Just below it belongs to (0, 0).
    assert_eq!(
        TilemapProjection::Orthogonal.cell_from_local(Vec2::new(0.999, 0.999), tws),
        IVec2::new(0, 0)
    );
    // Negative side: (-0.001, -0.001) is inside cell (-1, -1).
    assert_eq!(
        TilemapProjection::Orthogonal.cell_from_local(Vec2::new(-0.001, -0.001), tws),
        IVec2::new(-1, -1)
    );
}

#[test]
fn isometric_cell_from_local_picks_the_containing_diamond() {
    let tws = Vec2::new(1.0, 0.5);
    // Slightly inside cell (1, 0)'s diamond, off-centre toward (0, 0).
    let near_edge = iso_grid_to_local(Vec2::new(0.6, 0.0), tws);
    assert_eq!(
        TilemapProjection::Isometric.cell_from_local(near_edge, tws),
        IVec2::new(1, 0)
    );
    let near_origin = iso_grid_to_local(Vec2::new(0.4, 0.0), tws);
    assert_eq!(
        TilemapProjection::Isometric.cell_from_local(near_origin, tws),
        IVec2::new(0, 0)
    );
}
