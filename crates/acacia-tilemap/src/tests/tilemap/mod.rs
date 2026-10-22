use super::*;
use acacia_core::AssetId;

fn tile_data_handle() -> Handle<TileData> {
    Handle::<TileData>::new(AssetId::new())
}

fn tileset_handle() -> Handle<Tileset> {
    Handle::<Tileset>::new(AssetId::new())
}

#[test]
fn empty_constructor_fills_with_empty_cells() {
    let m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(3, 2), 0, 0);
    assert_eq!(m.tiles().len(), 6);
    assert!(m.tiles().iter().all(|t| t.is_empty()));
}

#[test]
fn empty_constructor_defaults_to_orthogonal_projection() {
    let m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
    assert_eq!(m.projection(), Projection::Orthogonal);
}

#[test]
fn with_projection_overrides_default() {
    let m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0)
        .with_projection(Projection::Isometric);
    assert_eq!(m.projection(), Projection::Isometric);
}

#[test]
fn size_zero_tilemap_has_no_cells_and_reports_empty() {
    let m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::ZERO, 0, 0);
    assert_eq!(m.cell_count(), 0);
    assert!(m.is_empty());
    assert!(m.tiles().is_empty());
}

#[test]
fn size_with_one_zero_axis_is_empty() {
    let m = Tilemap2D::empty(
        tileset_handle(),
        tile_data_handle(),
        UVec2::new(0, 32),
        0,
        0,
    );
    assert!(m.is_empty());
    assert_eq!(m.cell_count(), 0);
}

#[test]
fn with_tiles_rejects_length_mismatch() {
    let err = Tilemap2D::with_tiles(
        tileset_handle(),
        tile_data_handle(),
        UVec2::new(4, 4),
        0,
        0,
        vec![TileCell::EMPTY; 10],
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
fn linear_index_is_row_major() {
    let m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
    assert_eq!(m.linear_index(IVec2::new(0, 0)), Some(0));
    assert_eq!(m.linear_index(IVec2::new(3, 0)), Some(3));
    assert_eq!(m.linear_index(IVec2::new(0, 1)), Some(4));
    assert_eq!(m.linear_index(IVec2::new(3, 2)), Some(11));
    assert_eq!(m.linear_index(IVec2::new(4, 0)), None);
    assert_eq!(m.linear_index(IVec2::new(0, 3)), None);
}

#[test]
fn set_tile_in_bounds_succeeds_and_reads_back() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
    let before = m.revision();
    let transformed = TileCell::transformed(7, true, false, true);
    m.set_tile(IVec2::new(2, 1), transformed)
        .expect("in-bounds set");
    assert_eq!(m.get_tile(IVec2::new(2, 1)), transformed);
    assert!(m.revision() > before);
    // Sibling cell still empty.
    assert!(m.get_tile(IVec2::new(2, 2)).is_empty());
}

#[test]
fn unchanged_tile_write_does_not_bump_revision() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
    let before = m.revision();
    m.set_tile(IVec2::new(1, 1), TileCell::EMPTY)
        .expect("in-bounds set");
    assert_eq!(m.revision(), before);
}

#[test]
fn set_tile_out_of_bounds_errors_with_the_cell() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
    let err = m
        .set_tile(IVec2::new(4, 0), TileCell::new(1))
        .expect_err("OOB x must error");
    assert_eq!(
        err,
        OutOfBounds {
            cell: IVec2::new(4, 0),
            size: UVec2::new(4, 3)
        }
    );
    let err = m
        .set_tile(IVec2::new(0, 3), TileCell::new(1))
        .expect_err("OOB y must error");
    assert_eq!(err.cell, IVec2::new(0, 3));
}

#[test]
fn negative_cells_lie_outside_the_grid() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
    assert_eq!(m.linear_index(IVec2::new(-1, 0)), None);
    assert_eq!(m.linear_index(IVec2::new(0, -1)), None);
    assert!(m.get_tile(IVec2::new(-1, -1)).is_empty());
    let err = m
        .set_tile(IVec2::new(-1, 2), TileCell::new(1))
        .expect_err("a negative cell must error");
    assert_eq!(err.cell, IVec2::new(-1, 2));
    assert_eq!(
        err.to_string(),
        "cell (-1, 2) is outside tilemap of size (4, 3)"
    );
    assert!(m.tiles().iter().all(|t| t.is_empty()));
}

#[test]
fn set_tile_clamped_is_silent_no_op_outside_bounds() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
    m.set_tile_clamped(IVec2::new(99, 99), TileCell::new(7));
    m.set_tile_clamped(IVec2::new(-1, 0), TileCell::new(7));
    assert!(m.tiles().iter().all(|t| t.is_empty()));
}

#[test]
fn apply_tile_data_replaces_tiles_when_length_matches() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
    let data = TileData {
        tiles: vec![
            TileCell::new(0),
            TileCell::EMPTY,
            TileCell::new(1),
            TileCell::new(2),
        ],
    };
    let before = m.revision();
    m.apply_tile_data(&data).expect("matching length");
    assert_eq!(m.tiles(), data.tiles);
    assert!(m.revision() > before);
    let after = m.revision();
    m.apply_tile_data(&data).expect("same payload");
    assert_eq!(m.revision(), after);
}

#[test]
fn selecting_an_animation_frame_replaces_handle_size_and_clears_grid() {
    let first = tile_data_handle();
    let mut m = Tilemap2D::with_tiles(
        tileset_handle(),
        first,
        UVec2::new(2, 2),
        0,
        0,
        vec![TileCell::new(4); 4],
    )
    .unwrap();
    let next = tile_data_handle();
    let next_id = next.id();
    m.set_tile_data_frame(next, UVec2::new(3, 1));
    assert_eq!(m.tile_data().id(), next_id);
    assert_eq!(m.size(), UVec2::new(3, 1));
    assert_eq!(m.tiles(), vec![TileCell::EMPTY; 3]);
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
    for projection in [Projection::Orthogonal, Projection::Isometric] {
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
    let c = Projection::Orthogonal.cell_centre_local(IVec2::new(0, 0), tws);
    assert!((c - Vec2::new(0.5, 0.25)).abs().max_element() < 1e-6);
    let c = Projection::Orthogonal.cell_centre_local(IVec2::new(2, 1), tws);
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
        let c = Projection::Isometric.cell_centre_local(cell, tws);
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
        Projection::Orthogonal.cell_from_local(Vec2::new(1.0, 1.0), tws),
        IVec2::new(1, 1)
    );
    // Just below it belongs to (0, 0).
    assert_eq!(
        Projection::Orthogonal.cell_from_local(Vec2::new(0.999, 0.999), tws),
        IVec2::new(0, 0)
    );
    // Negative side: (-0.001, -0.001) is inside cell (-1, -1).
    assert_eq!(
        Projection::Orthogonal.cell_from_local(Vec2::new(-0.001, -0.001), tws),
        IVec2::new(-1, -1)
    );
}

#[test]
fn isometric_cell_from_local_picks_the_containing_diamond() {
    let tws = Vec2::new(1.0, 0.5);
    // Slightly inside cell (1, 0)'s diamond, off-centre toward (0, 0).
    let near_edge = iso_grid_to_local(Vec2::new(0.6, 0.0), tws);
    assert_eq!(
        Projection::Isometric.cell_from_local(near_edge, tws),
        IVec2::new(1, 0)
    );
    let near_origin = iso_grid_to_local(Vec2::new(0.4, 0.0), tws);
    assert_eq!(
        Projection::Isometric.cell_from_local(near_origin, tws),
        IVec2::new(0, 0)
    );
}

#[test]
fn apply_tile_data_rejects_length_mismatch() {
    let mut m = Tilemap2D::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
    let data = TileData {
        tiles: vec![TileCell::new(0), TileCell::new(1)],
    };
    let err = m.apply_tile_data(&data).expect_err("length mismatch");
    assert_eq!(
        err,
        TileDataLenMismatch {
            expected: 4,
            actual: 2
        }
    );
}
