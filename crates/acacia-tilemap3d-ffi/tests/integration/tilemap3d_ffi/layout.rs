//! The cell layout, stagger and hex side over FFI, and the neighbours and
//! coordinates they drive.

use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};
use acacia_tilemap3d::TilemapCellLayout;
use acacia_tilemap3d_ffi::{
    acacia_tilemap3d_get_cell_layout, acacia_tilemap3d_get_hex_side_length, acacia_tilemap3d_get_stagger_axis,
    acacia_tilemap3d_get_stagger_index, acacia_tilemap3d_local_to_tile, acacia_tilemap3d_neighbors,
    acacia_tilemap3d_set_cell_layout, acacia_tilemap3d_set_hex_side_length, acacia_tilemap3d_set_stagger_axis,
    acacia_tilemap3d_set_stagger_index, acacia_tilemap3d_tile_to_local,
};

use super::*;

fn code(entity: FfiEntity, get: extern "C" fn(FfiEntity, Out<'_, u8>) -> StatusCode) -> u8 {
    let mut out = Slot::new(u8::MAX);
    assert_eq!(get(entity, out.out()), StatusCode::Ok);
    out.get()
}

fn hex_side(entity: FfiEntity) -> f32 {
    let mut out = Slot::new(f32::NAN);
    assert_eq!(acacia_tilemap3d_get_hex_side_length(entity, out.out()), StatusCode::Ok);
    out.get()
}

/// The neighbours the export lists for `cell`, read into room for `capacity`.
fn neighbors(entity: FfiEntity, cell: Vector3Int, capacity: usize) -> (i32, Vec<Vector3Int>) {
    let mut cells = vec![i32::MIN; capacity * 3];
    let mut count = Slot::new(-1);
    let pointer = if capacity == 0 {
        std::ptr::null_mut()
    } else {
        cells.as_mut_ptr()
    };
    // SAFETY: `cells` holds `capacity` triples, or the pointer is null with a
    // zero capacity.
    let status =
        unsafe { acacia_tilemap3d_neighbors(entity, cell.x, cell.y, cell.z, pointer, capacity as i32, count.out()) };
    assert_eq!(status, StatusCode::Ok);
    let listed = cells
        .chunks(3)
        .map(|triple| Vector3Int::new(triple[0], triple[1], triple[2]))
        .collect();
    (count.get(), listed)
}

#[test]
fn ffi_layout_settings_round_trip_and_reject_unknown_codes() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        assert_eq!(code(entity, acacia_tilemap3d_get_cell_layout), 0);
        assert_eq!(code(entity, acacia_tilemap3d_get_stagger_axis), 0);
        assert_eq!(code(entity, acacia_tilemap3d_get_stagger_index), 0);
        assert_eq!(hex_side(entity), 0.0);

        assert_eq!(acacia_tilemap3d_set_cell_layout(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_stagger_axis(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_stagger_index(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_hex_side_length(entity, 0.25), StatusCode::Ok);
        assert_eq!(code(entity, acacia_tilemap3d_get_cell_layout), 1);
        assert_eq!(code(entity, acacia_tilemap3d_get_stagger_axis), 1);
        assert_eq!(code(entity, acacia_tilemap3d_get_stagger_index), 1);
        assert_eq!(hex_side(entity), 0.25);
        scope.with_mut(|world| {
            assert_eq!(
                live(world, entity, Tilemap3D::cell_layout),
                TilemapCellLayout::Hexagonal
            );
            assert_eq!(live(world, entity, Tilemap3D::stagger_axis), TilemapStaggerAxis::X);
            assert_eq!(live(world, entity, Tilemap3D::stagger_index), TilemapStaggerIndex::Even);
        });

        assert_eq!(acacia_tilemap3d_set_cell_layout(entity, 2), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "cell layout 2 is not below 2");
        assert_eq!(
            acacia_tilemap3d_set_stagger_axis(entity, 9),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_tilemap3d_set_stagger_index(entity, 2),
            StatusCode::InvalidArgument
        );
        for bad in [-0.5, f32::NAN, f32::INFINITY] {
            assert_eq!(
                acacia_tilemap3d_set_hex_side_length(entity, bad),
                StatusCode::InvalidArgument,
                "{bad}"
            );
        }
        assert_eq!(code(entity, acacia_tilemap3d_get_cell_layout), 1);
        assert_eq!(hex_side(entity), 0.25);
        assert_eq!(
            acacia_tilemap3d_get_cell_layout(entity, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out_cell_layout: null pointer");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_deferred_layout_writes_read_back_before_the_flush() {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_tilemap3d_set_cell_layout(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_hex_side_length(entity, 0.5), StatusCode::Ok);
        assert_eq!(code(entity, acacia_tilemap3d_get_cell_layout), 1);
        assert_eq!(hex_side(entity), 0.5);
        scope.with_mut(|world| {
            assert_eq!(live(world, entity, Tilemap3D::cell_layout), TilemapCellLayout::Square);
        });
        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        scope.with_mut(|world| {
            assert_eq!(
                live(world, entity, Tilemap3D::cell_layout),
                TilemapCellLayout::Hexagonal
            );
            assert_eq!(live(world, entity, Tilemap3D::hex_side_length), 0.5);
        });
    })
    .expect("no world is bound");
    reset_dispatch_state();
}

#[test]
fn ffi_neighbors_and_coordinates_follow_the_hexagonal_layout() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = spawn_tilemap(loaded_tileset(), &[]);
        let (count, cells) = neighbors(entity, Vector3Int::new(2, 3, 4), 10);
        assert_eq!(count, 10);
        assert_eq!(
            cells[..6],
            [
                Vector3Int::new(3, 3, 4),
                Vector3Int::new(2, 3, 3),
                Vector3Int::new(1, 3, 4),
                Vector3Int::new(2, 3, 5),
                Vector3Int::new(2, 4, 4),
                Vector3Int::new(2, 2, 4),
            ]
        );

        assert_eq!(
            acacia_tilemap3d_set_cell_size(entity, ffi(Vector3::new(2.0, 1.0, 2.0))),
            StatusCode::Ok
        );
        assert_eq!(acacia_tilemap3d_set_cell_layout(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_tilemap3d_set_hex_side_length(entity, 1.0), StatusCode::Ok);
        let (count, cells) = neighbors(entity, Vector3Int::ZERO, 10);
        assert_eq!(count, 8);
        assert_eq!(cells[6..8], [Vector3Int::UP, -Vector3Int::UP]);
        let (count, cells) = neighbors(entity, Vector3Int::ZERO, 7);
        assert_eq!(count, 8, "the count arrives even when the cells do not fit");
        assert!(
            cells
                .iter()
                .all(|&cell| cell == Vector3Int::new(i32::MIN, i32::MIN, i32::MIN))
        );
        assert_eq!(neighbors(entity, Vector3Int::ZERO, 0).0, 8);

        // Odd rows sit half a cell along +X and 1.5 along +Z.
        let mut out = Slot::new(ffi(Vector3::splat(f32::NAN)));
        assert_eq!(
            acacia_tilemap3d_tile_to_local(entity, 0, 0, 1, out.out()),
            StatusCode::Ok
        );
        assert_eq!(vec3(out.get()), Vector3::new(2.0, 0.5, 2.5));
        let mut cell = Slot::new([i32::MIN; 3]);
        assert_eq!(
            acacia_tilemap3d_local_to_tile(entity, out.get(), cell.out()),
            StatusCode::Ok
        );
        assert_eq!(cell.get(), [0, 0, 1]);
    })
    .expect("no world is bound");
}
