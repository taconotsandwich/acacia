//! The managed `TileData3D` codec over FFI: an opaque handle decoded from
//! and encoded to `TileData3D` asset bytes, edited with `Tilemap3D`'s cell
//! rules.

use std::ffi::c_void;

use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap::tilemap3d::TileData3D;
use acacia_tilemap::tilemap3d::ffi::{
    acacia_tilemap3d_tile_data_box_fill, acacia_tilemap3d_tile_data_compress_bounds,
    acacia_tilemap3d_tile_data_decode, acacia_tilemap3d_tile_data_dispose,
    acacia_tilemap3d_tile_data_encode, acacia_tilemap3d_tile_data_get_cell_bounds,
    acacia_tilemap3d_tile_data_get_tile, acacia_tilemap3d_tile_data_get_used_cell_count,
    acacia_tilemap3d_tile_data_get_used_cells, acacia_tilemap3d_tile_data_new,
    acacia_tilemap3d_tile_data_raycast, acacia_tilemap3d_tile_data_resize_bounds,
    acacia_tilemap3d_tile_data_set_tile,
};

use super::*;

fn data_bounds(data: *const c_void) -> BoundsInt {
    let mut out = [i32::MIN; 6];
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_get_cell_bounds(data, out.as_mut_ptr()) },
        StatusCode::Ok
    );
    BoundsInt::new(
        IVec3::new(out[0], out[1], out[2]),
        IVec3::new(out[3], out[4], out[5]),
    )
}

fn data_tile(data: *const c_void, cell: IVec3) -> (i32, u8) {
    let (mut tile, mut turn) = (i32::MIN, u8::MAX);
    assert_eq!(
        unsafe {
            acacia_tilemap3d_tile_data_get_tile(data, cell.x, cell.y, cell.z, &mut tile, &mut turn)
        },
        StatusCode::Ok
    );
    (tile, turn)
}

fn set_data_tile(data: *mut c_void, cell: IVec3, tile_id: i32, turn: u8) -> StatusCode {
    unsafe { acacia_tilemap3d_tile_data_set_tile(data, cell.x, cell.y, cell.z, tile_id, turn) }
}

fn encode(data: *const c_void) -> Vec<u8> {
    let mut len = -1;
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_encode(data, std::ptr::null_mut(), 0, &mut len) },
        StatusCode::Ok
    );
    let mut bytes = vec![0u8; len as usize];
    let mut copied = -1;
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_encode(data, bytes.as_mut_ptr(), len, &mut copied) },
        StatusCode::Ok
    );
    assert_eq!(copied, len);
    bytes
}

#[test]
fn ffi_tile_data_round_trips_through_the_asset_bytes() {
    let data = acacia_tilemap3d_tile_data_new();
    assert_eq!(data_bounds(data), BoundsInt::default());
    assert_eq!(
        set_data_tile(data, IVec3::new(2, -1, 5), 7, 11),
        StatusCode::Ok
    );
    assert_eq!(
        set_data_tile(data, IVec3::new(-1, 1, 0), 0, 0),
        StatusCode::Ok
    );
    assert_eq!(data_bounds(data), bounds([-1, -1, 0], [4, 3, 6]));

    let bytes = encode(data);
    // The bytes are the asset payload the importer and loader read.
    let parsed = TileData3D::from_bytes(&bytes).expect("canonical bytes");
    assert_eq!(
        parsed.get_tile(IVec3::new(2, -1, 5)),
        TileCell3D::new(7, orientation(11))
    );

    let decoded = unsafe { acacia_tilemap3d_tile_data_decode(bytes.as_ptr(), bytes.len() as i32) };
    assert!(!decoded.is_null());
    assert_eq!(data_bounds(decoded), bounds([-1, -1, 0], [4, 3, 6]));
    assert_eq!(data_tile(decoded, IVec3::new(2, -1, 5)), (7, 11));
    assert_eq!(data_tile(decoded, IVec3::new(-1, 1, 0)), (0, 0));
    assert_eq!(data_tile(decoded, IVec3::new(40, 40, 40)), (-1, 0));
    assert_eq!(encode(decoded), bytes);

    // A short buffer receives the length only.
    let (mut short, mut buf) = (-1, [0xaau8; 2]);
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_encode(decoded, buf.as_mut_ptr(), 2, &mut short) },
        StatusCode::Ok
    );
    assert_eq!((short as usize, buf), (bytes.len(), [0xaa; 2]));

    unsafe {
        acacia_tilemap3d_tile_data_dispose(decoded);
        acacia_tilemap3d_tile_data_dispose(data);
    }
}

#[test]
fn ffi_tile_data_edits_follow_the_tilemap_rules() {
    let data = acacia_tilemap3d_tile_data_new();
    let area = bounds([0, 0, 0], [2, 1, 3]);
    let (p, s) = (area.position(), area.size());
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_box_fill(data, p.x, p.y, p.z, s.x, s.y, s.z, 4, 6) },
        StatusCode::Ok
    );
    let mut count = -1;
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_get_used_cell_count(data, &mut count) },
        StatusCode::Ok
    );
    assert_eq!(count, 6);
    let mut cells = [i32::MIN; 18];
    let mut copied = -1;
    assert_eq!(
        unsafe {
            acacia_tilemap3d_tile_data_get_used_cells(data, cells.as_mut_ptr(), 6, &mut copied)
        },
        StatusCode::Ok
    );
    assert_eq!(copied, 6);
    let mut read: Vec<IVec3> = cells
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[x, y, z]| IVec3::new(x, y, z))
        .collect();
    read.sort_by_key(|c| (c.x, c.y, c.z));
    let mut every: Vec<IVec3> = area.cells().collect();
    every.sort_by_key(|c| (c.x, c.y, c.z));
    assert_eq!(read, every);

    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_resize_bounds(data, 1, 0, 0, 1, 1, 3) },
        StatusCode::Ok
    );
    assert_eq!(data_tile(data, IVec3::new(0, 0, 0)), (-1, 0));
    assert_eq!(data_tile(data, IVec3::new(1, 0, 2)), (4, 6));
    assert_eq!(
        set_data_tile(data, IVec3::new(1, 0, 0), -1, 0),
        StatusCode::Ok
    );
    assert_eq!(
        set_data_tile(data, IVec3::new(1, 0, 1), -1, 0),
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_compress_bounds(data) },
        StatusCode::Ok
    );
    assert_eq!(data_bounds(data), bounds([1, 0, 2], [1, 1, 1]));

    // Codec handles carry no tileset, so any id is a tile; -1 clears, and
    // other negatives, orientations from 24 and bad boxes are refused.
    assert_eq!(set_data_tile(data, IVec3::ZERO, 90_000, 0), StatusCode::Ok);
    assert_eq!(
        set_data_tile(data, IVec3::ZERO, -2, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_data_tile(data, IVec3::ZERO, 0, 24),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_data_tile(data, IVec3::new(i32::MAX, 0, 0), 0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_box_fill(data, 0, 0, 0, -1, 1, 1, 0, 0) },
        StatusCode::InvalidArgument
    );

    unsafe { acacia_tilemap3d_tile_data_dispose(data) };
}

#[test]
fn ffi_tile_data_raycast_walks_local_cells() {
    let data = acacia_tilemap3d_tile_data_new();
    assert_eq!(
        set_data_tile(data, IVec3::new(5, 0, 0), 3, 9),
        StatusCode::Ok
    );

    let cast = |cell_size: Vec3, max_distance: f32| {
        let (mut cell, mut normal) = ([i32::MIN; 3], [i32::MIN; 3]);
        let (mut distance, mut tile, mut turn, mut found) = (f32::NAN, i32::MIN, u8::MAX, u8::MAX);
        let status = unsafe {
            acacia_tilemap3d_tile_data_raycast(
                data,
                ffi(Vec3::splat(0.5)),
                ffi(Vec3::X),
                ffi(cell_size),
                max_distance,
                cell.as_mut_ptr(),
                normal.as_mut_ptr(),
                &mut distance,
                &mut tile,
                &mut turn,
                &mut found,
            )
        };
        (
            status,
            found,
            IVec3::from_array(cell),
            IVec3::from_array(normal),
            distance,
            tile,
            turn,
        )
    };

    let (status, found, cell, normal, distance, tile, turn) = cast(Vec3::ONE, 10.0);
    assert_eq!((status, found), (StatusCode::Ok, 1));
    assert_eq!(
        (cell, normal, tile, turn),
        (IVec3::new(5, 0, 0), IVec3::NEG_X, 3, 9)
    );
    assert!((distance - 4.5).abs() < 1e-4, "{distance}");
    assert_eq!(cast(Vec3::ONE, 4.4).1, 0);
    // Cells of two units put the tile at x = 10, past reach.
    assert_eq!(cast(Vec3::splat(2.0), 8.5).1, 0);
    assert_eq!(cast(Vec3::ONE, -1.0).0, StatusCode::InvalidArgument);
    assert_eq!(
        cast(Vec3::splat(f32::NAN), 1.0).0,
        StatusCode::InvalidArgument
    );

    unsafe { acacia_tilemap3d_tile_data_dispose(data) };
}

#[test]
fn ffi_tile_data_refuses_bad_bytes_and_null_handles() {
    let junk = [0u8, 1, 2, 3];
    let decoded = unsafe { acacia_tilemap3d_tile_data_decode(junk.as_ptr(), junk.len() as i32) };
    assert!(decoded.is_null());
    assert!(!peek_last_error().is_empty());
    assert!(unsafe { acacia_tilemap3d_tile_data_decode(std::ptr::null(), 4) }.is_null());
    assert!(unsafe { acacia_tilemap3d_tile_data_decode(junk.as_ptr(), -1) }.is_null());

    let mut out = [0i32; 6];
    let mut len = 0i32;
    assert_eq!(
        unsafe { acacia_tilemap3d_tile_data_get_cell_bounds(std::ptr::null(), out.as_mut_ptr()) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_data_tile(std::ptr::null_mut(), IVec3::ZERO, 0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "null tile data handle");
    assert_eq!(
        unsafe {
            acacia_tilemap3d_tile_data_encode(std::ptr::null(), std::ptr::null_mut(), 0, &mut len)
        },
        StatusCode::InvalidArgument
    );
    // Disposing null is a no-op.
    unsafe { acacia_tilemap3d_tile_data_dispose(std::ptr::null_mut()) };
}
