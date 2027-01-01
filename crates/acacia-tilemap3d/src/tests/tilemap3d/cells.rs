use acacia_core::engine::ToScript;
use acacia_core::{BoundsInt, Vector3Int};
use glam::IVec3;

use crate::{CellOrientation, TileCell3D, TileData3D, TilemapBoundsError3D, chunk_cell, chunk_key, local_index};

fn tile(id: u32) -> TileCell3D {
    TileCell3D::new(id, CellOrientation::IDENTITY)
}

fn bounds(min: [i32; 3], size: [i32; 3]) -> BoundsInt {
    BoundsInt::new(Vector3Int::from_array(min), Vector3Int::from_array(size))
}

#[test]
fn tile_cell_3d_packs_the_tile_id_and_orientation() {
    let turned = CellOrientation::new(23).unwrap();
    let cell = TileCell3D::new(u32::MAX, turned);
    assert_eq!((cell.tile_id(), cell.orientation()), (Some(u32::MAX), turned));
    let zero = TileCell3D::new(0, CellOrientation::IDENTITY);
    assert!(!zero.is_empty());
    assert_eq!(zero.tile_id(), Some(0));
    assert!(TileCell3D::EMPTY.is_empty());
    assert_eq!(TileCell3D::EMPTY.tile_id(), None);
    assert_eq!(TileCell3D::EMPTY.orientation(), CellOrientation::IDENTITY);
    assert_eq!(TileCell3D::default(), TileCell3D::EMPTY);
}

#[test]
fn chunk_keys_and_local_indices_cover_negative_and_extreme_cells() {
    let cases = [
        (IVec3::ZERO, IVec3::ZERO, 0),
        (IVec3::new(15, 0, 0), IVec3::ZERO, 15),
        (IVec3::new(16, 0, 0), IVec3::X, 0),
        (IVec3::new(0, 1, 0), IVec3::ZERO, 16),
        (IVec3::new(0, 0, 1), IVec3::ZERO, 256),
        (IVec3::NEG_ONE, IVec3::NEG_ONE, 4095),
        (IVec3::new(-16, -17, 0), IVec3::new(-1, -2, 0), 15 * 16),
    ];
    for (cell, key, local) in cases {
        assert_eq!((chunk_key(cell), local_index(cell)), (key, local), "{cell}");
        assert_eq!(chunk_cell(key, local), cell);
    }
    for cell in [
        IVec3::splat(i32::MIN),
        IVec3::splat(i32::MAX),
        IVec3::new(i32::MIN, 7, i32::MAX),
    ] {
        assert_eq!(chunk_cell(chunk_key(cell), local_index(cell)), cell);
    }
}

#[test]
fn set_tile_outside_bounds_grows_them() {
    let mut data = TileData3D::new();
    assert_eq!(data.cell_bounds(), BoundsInt::default());
    assert_eq!(data.set_tile(Vector3Int::new(2, -1, 3), tile(7)), Ok(true));
    assert_eq!(data.cell_bounds(), bounds([2, -1, 3], [1, 1, 1]));
    assert_eq!(data.set_tile(Vector3Int::new(-1, 1, 0), tile(4)), Ok(true));
    assert_eq!(data.cell_bounds(), bounds([-1, -1, 0], [4, 3, 4]));
    assert_eq!(data.get_tile(Vector3Int::new(2, -1, 3)), tile(7));
    assert_eq!(data.get_tile(Vector3Int::new(-1, 1, 0)), tile(4));
    assert_eq!(data.get_tile(Vector3Int::new(0, 0, 0)), TileCell3D::EMPTY);
    assert_eq!(data.get_tile(Vector3Int::new(90, 0, 0)), TileCell3D::EMPTY);
    assert_eq!(data.used_cell_count(), 2);

    let revision = data.content_revision();
    assert_eq!(data.set_tile(Vector3Int::new(2, -1, 3), tile(7)), Ok(false));
    assert_eq!(data.set_tile(Vector3Int::new(50, 0, 0), TileCell3D::EMPTY), Ok(false));
    assert_eq!(data.content_revision(), revision);
    assert_eq!(data.cell_bounds(), bounds([-1, -1, 0], [4, 3, 4]));

    let turned = TileCell3D::new(7, CellOrientation::new(5).unwrap());
    assert_eq!(data.set_tile(Vector3Int::new(2, -1, 3), turned), Ok(true));
    assert!(data.content_revision() > revision);
    assert_eq!(data.get_tile(Vector3Int::new(2, -1, 3)), turned);

    let before = data.clone();
    let far = IVec3::new(i32::MAX, 0, 0);
    assert_eq!(
        data.set_tile(far.to_script(), tile(1)),
        Err(TilemapBoundsError3D::Overflow {
            bounds: before.cell_bounds(),
            cell: far.to_script()
        })
    );
    assert_eq!(data, before);
    assert_eq!(data.content_revision(), before.content_revision());
}

#[test]
fn resize_bounds_removes_cells_outside() {
    let mut data = TileData3D::new();
    for cell in [
        IVec3::new(0, 0, 0),
        IVec3::new(3, 0, 0),
        IVec3::new(20, 0, 0),
        IVec3::new(-5, 2, -9),
    ] {
        data.set_tile(cell.to_script(), tile(1)).unwrap();
    }
    let chunks = data.chunk_keys().len();
    assert_eq!(chunks, 3);

    assert!(data.resize_bounds(bounds([1, 0, 0], [30, 1, 1])));
    assert_eq!(data.cell_bounds(), bounds([1, 0, 0], [30, 1, 1]));
    assert_eq!(data.used_cell_count(), 2);
    assert_eq!(data.get_tile(Vector3Int::new(0, 0, 0)), TileCell3D::EMPTY);
    assert_eq!(data.get_tile(Vector3Int::new(-5, 2, -9)), TileCell3D::EMPTY);
    assert_eq!(data.get_tile(Vector3Int::new(3, 0, 0)), tile(1));
    assert_eq!(data.get_tile(Vector3Int::new(20, 0, 0)), tile(1));
    assert_eq!(data.chunk_keys().len(), chunks, "resize keeps emptied chunks");
    assert!(data.chunk_by_key(IVec3::new(-1, 0, -1)).unwrap().is_empty());
    assert!(!data.resize_bounds(bounds([1, 0, 0], [30, 1, 1])));

    assert!(data.resize_bounds(BoundsInt::default()));
    assert_eq!(data.used_cell_count(), 0);
    assert_eq!(data.get_used_cells().count(), 0);
}

#[test]
fn compress_bounds_frees_empty_chunks() {
    let mut data = TileData3D::new();
    data.set_tile(Vector3Int::new(1, 2, 3), tile(1)).unwrap();
    data.set_tile(Vector3Int::new(4, 2, 3), tile(2)).unwrap();
    data.set_tile(Vector3Int::new(40, 0, 0), tile(3)).unwrap();
    data.set_tile(Vector3Int::new(40, 0, 0), TileCell3D::EMPTY).unwrap();
    assert_eq!(data.chunk_keys(), vec![IVec3::ZERO, IVec3::new(2, 0, 0)]);
    assert_eq!(data.cell_bounds(), bounds([1, 0, 0], [40, 3, 4]));

    assert!(data.compress_bounds());
    assert_eq!(data.chunk_keys(), vec![IVec3::ZERO]);
    assert_eq!(data.cell_bounds(), bounds([1, 2, 3], [4, 1, 1]));
    assert_eq!(data.get_tile(Vector3Int::new(4, 2, 3)), tile(2));
    assert!(!data.compress_bounds());

    assert!(data.clear_cells());
    assert!(!data.clear_cells());
    assert_eq!(data.chunk_keys(), vec![IVec3::ZERO], "clearing keeps chunks");
    assert!(data.compress_bounds());
    assert_eq!(data.cell_bounds(), BoundsInt::default());
    assert!(data.chunk_keys().is_empty());
}

#[test]
fn box_fill_sets_every_cell_and_clearing_stays_inside_the_bounds() {
    let mut data = TileData3D::new();
    let area = bounds([-1, 0, 14], [3, 2, 4]);
    assert_eq!(data.box_fill(area, tile(9)), Ok(true));
    assert_eq!(data.cell_bounds(), area);
    assert_eq!(data.used_cell_count(), 24);
    assert!(area.cells().all(|cell| data.get_tile(cell) == tile(9)));
    assert_eq!(data.chunk_keys().len(), 4);
    assert_eq!(data.box_fill(area, tile(9)), Ok(false));
    assert_eq!(data.box_fill(bounds([0, 0, 0], [5, 0, 5]), tile(1)), Ok(false));

    let revision = data.content_revision();
    assert_eq!(
        data.box_fill(bounds([100, 100, 100], [2, 2, 2]), TileCell3D::EMPTY),
        Ok(false)
    );
    assert_eq!(data.content_revision(), revision);
    assert_eq!(
        data.box_fill(bounds([0, -5, -5], [50, 50, 50]), TileCell3D::EMPTY),
        Ok(true)
    );
    assert_eq!(data.used_cell_count(), 8);
    assert_eq!(data.cell_bounds(), area);

    let before = data.clone();
    let huge = BoundsInt::new(IVec3::splat(i32::MAX - 2).to_script(), IVec3::splat(2).to_script());
    assert!(data.box_fill(huge, tile(1)).is_err());
    assert_eq!(data, before);
}

/// Data with one cell in chunk `(0, 0, 0)` and one in chunk `(1, 0, 0)`.
fn two_chunks() -> TileData3D {
    let mut data = TileData3D::new();
    data.set_tile(Vector3Int::new(3, 4, 5), tile(1)).unwrap();
    data.set_tile(Vector3Int::new(20, 0, 0), tile(2)).unwrap();
    data
}

fn assert_unchanged(data: &TileData3D, before: &TileData3D) {
    assert_eq!(data, before);
    assert_eq!(data.cell_bounds(), before.cell_bounds());
    assert_eq!(data.used_cell_count(), before.used_cell_count());
    assert_eq!(data.content_revision(), before.content_revision());
    assert_eq!(data.chunk_keys(), before.chunk_keys());
}

#[test]
fn a_fill_with_more_chunks_than_memory_can_address_fails_and_changes_nothing() {
    let mut data = two_chunks();
    let before = data.clone();
    let area = BoundsInt::new(IVec3::splat(-(1 << 30)).to_script(), IVec3::splat(i32::MAX).to_script());
    assert_eq!(
        data.box_fill(area, tile(7)),
        Err(TilemapBoundsError3D::Allocation { area })
    );
    assert_unchanged(&data, &before);
}

#[test]
fn fills_whose_chunks_the_allocator_refuses_fail_and_change_nothing() {
    use acacia_benchmark_support::refusing_allocations_over;

    let mut data = two_chunks();
    let before = data.clone();
    // One chunk's cells take 64 KiB; the limit leaves room for the map.
    let limit = 16 * 1024;
    for area in [bounds([0, 0, 0], [16, 16, 16]), bounds([32, 0, 0], [16, 16, 16])] {
        assert_eq!(
            refusing_allocations_over(limit, || data.box_fill(area, tile(7))),
            Err(TilemapBoundsError3D::Allocation { area }),
            "{area}"
        );
        assert_unchanged(&data, &before);
    }

    let area = bounds([32, 0, 0], [16, 16, 16]);
    assert_eq!(data.box_fill(area, tile(7)), Ok(true));
    assert_eq!(data.used_cell_count(), 2 + 4096);
    assert_eq!(data.chunk_keys().len(), 3);
}

#[test]
fn fills_reach_the_last_cells_of_i32() {
    for min in [i32::MIN, i32::MAX - 3] {
        let mut data = TileData3D::new();
        let area = BoundsInt::new(IVec3::splat(min).to_script(), IVec3::splat(3).to_script());
        assert_eq!(data.box_fill(area, tile(4)), Ok(true));
        assert_eq!(data.cell_bounds(), area);
        assert_eq!(data.used_cell_count(), 27);
        assert!(area.cells().all(|cell| data.get_tile(cell) == tile(4)));
    }
}

#[test]
fn used_cells_run_chunk_by_chunk_in_key_order() {
    let mut data = TileData3D::new();
    let cells = [
        (IVec3::new(17, 0, 0), 1),
        (IVec3::new(-3, 0, 0), 2),
        (IVec3::new(5, 1, 0), 1),
        (IVec3::new(4, 0, 0), 3),
    ];
    for (cell, id) in cells {
        data.set_tile(cell.to_script(), tile(id)).unwrap();
    }
    let used: Vec<_> = data
        .get_used_cells()
        .map(|(cell, cell_tile)| (cell, cell_tile.tile_id()))
        .collect();
    assert_eq!(
        used,
        vec![
            (Vector3Int::new(-3, 0, 0), Some(2)),
            (Vector3Int::new(4, 0, 0), Some(3)),
            (Vector3Int::new(5, 1, 0), Some(1)),
            (Vector3Int::new(17, 0, 0), Some(1)),
        ]
    );
    let ones: Vec<_> = data.used_cells_by_tile(1).collect();
    assert_eq!(ones, vec![IVec3::new(5, 1, 0), IVec3::new(17, 0, 0)].to_script());
}

#[test]
fn chunk_revisions_mark_only_the_chunks_an_edit_touched() {
    let mut data = TileData3D::new();
    data.set_tile(Vector3Int::ZERO, tile(1)).unwrap();
    data.set_tile(Vector3Int::new(16, 0, 0), tile(1)).unwrap();
    let (a, b) = (IVec3::ZERO, IVec3::X);
    let before = (
        data.chunk_by_key(a).unwrap().revision(),
        data.chunk_by_key(b).unwrap().revision(),
    );

    data.set_tile(Vector3Int::new(1, 0, 0), tile(2)).unwrap();
    assert!(data.chunk_by_key(a).unwrap().revision() > before.0);
    assert_eq!(data.chunk_by_key(b).unwrap().revision(), before.1);
    assert_eq!(data.content_revision(), data.chunk_by_key(a).unwrap().revision());

    data.resize_bounds(bounds([0, 0, 0], [16, 1, 1]));
    assert!(data.chunk_by_key(b).unwrap().revision() > before.1);
    assert!(data.chunk_by_key(b).unwrap().is_empty());
}

#[test]
fn equality_ignores_revisions_and_empty_chunks() {
    let mut edited = TileData3D::new();
    edited.set_tile(Vector3Int::new(1, 1, 1), tile(5)).unwrap();
    edited.set_tile(Vector3Int::new(40, 1, 1), tile(5)).unwrap();
    edited.set_tile(Vector3Int::new(40, 1, 1), TileCell3D::EMPTY).unwrap();
    edited.resize_bounds(bounds([1, 1, 1], [1, 1, 1]));

    let mut fresh = TileData3D::new();
    fresh.set_tile(Vector3Int::new(1, 1, 1), tile(5)).unwrap();
    assert_ne!(edited.content_revision(), fresh.content_revision());
    assert_eq!(edited, fresh);
    assert_eq!(fresh, edited);
    fresh.set_tile(Vector3Int::new(1, 1, 1), tile(6)).unwrap();
    assert_ne!(edited, fresh);
}

#[test]
fn tilemap3d_compress_bounds_shrinks_after_clearing_edge_cell() {
    let mut tilemap = crate::Tilemap3D::new();
    tilemap.set_tile(Vector3Int::ZERO, tile(1)).unwrap();
    tilemap.set_tile(Vector3Int::new(40, 0, 0), tile(2)).unwrap();
    tilemap.set_tile(Vector3Int::new(40, 0, 0), TileCell3D::EMPTY).unwrap();

    assert!(tilemap.compress_bounds());
    assert_eq!(tilemap.cell_bounds(), bounds([0, 0, 0], [1, 1, 1]));
    assert!(!tilemap.compress_bounds());
}

#[test]
fn bounds_error_display_includes_cell_and_bounds() {
    let error = TilemapBoundsError3D::Overflow {
        bounds: bounds([1, 2, 3], [4, 5, 6]),
        cell: Vector3Int::new(9, 8, 7),
    };
    let text = error.to_string();
    assert!(text.contains("(9, 8, 7)"), "got: {text}");
    assert!(text.contains("too far from tilemap bounds"), "got: {text}");

    let area = bounds([1, 2, 3], [4, 5, 6]);
    let text = TilemapBoundsError3D::Allocation { area }.to_string();
    assert!(text.contains(&format!("chunks of tilemap area {area}")), "got: {text}");
}

#[test]
fn clear_all_cells_bumps_revision_and_empties_chunks() {
    let mut data = TileData3D::new();
    assert!(!data.clear_cells());

    data.set_tile(Vector3Int::ZERO, tile(1)).unwrap();
    data.set_tile(Vector3Int::new(1, 0, 0), tile(2)).unwrap();
    let rev_before = data.content_revision();

    assert!(data.clear_cells());
    assert_eq!(data.content_revision(), rev_before + 1);
    assert_eq!(data.used_cell_count(), 0);
    assert!(data.chunk_by_key(IVec3::ZERO).unwrap().is_empty());
    assert_eq!(data.chunk_by_key(IVec3::ZERO).unwrap().revision(), rev_before + 1);
}
