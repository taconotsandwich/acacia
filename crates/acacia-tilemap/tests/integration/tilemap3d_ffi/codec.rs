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
    let mut out = Slot::new([i32::MIN; 6]);
    // SAFETY: the tests pass `data` as a live handle.
    let status = unsafe { acacia_tilemap3d_tile_data_get_cell_bounds(data, out.out()) };
    assert_eq!(status, StatusCode::Ok);
    let [x, y, z, width, height, depth] = out.get();
    BoundsInt::new(IVec3::new(x, y, z), IVec3::new(width, height, depth))
}

fn data_tile(data: *const c_void, cell: IVec3) -> (i32, u8) {
    let (mut tile, mut turn) = (Slot::new(i32::MIN), Slot::new(u8::MAX));
    // SAFETY: the tests pass `data` as a live handle.
    let status = unsafe {
        acacia_tilemap3d_tile_data_get_tile(data, cell.x, cell.y, cell.z, tile.out(), turn.out())
    };
    assert_eq!(status, StatusCode::Ok);
    (tile.get(), turn.get())
}

fn set_data_tile(data: *mut c_void, cell: IVec3, tile_id: i32, turn: u8) -> StatusCode {
    // SAFETY: the tests pass `data` as a live handle that nothing else
    // holds, or null, which the export refuses.
    unsafe { acacia_tilemap3d_tile_data_set_tile(data, cell.x, cell.y, cell.z, tile_id, turn) }
}

fn decode(bytes: &[u8]) -> *mut c_void {
    let len = i32::try_from(bytes.len()).expect("test bytes fit an i32 length");
    // SAFETY: `bytes` holds `len` readable bytes.
    unsafe { acacia_tilemap3d_tile_data_decode(bytes.as_ptr(), len) }
}

/// Encodes `data` into `buf_len` bytes at `out_buf`, returning the status
/// and the length the export reported.
///
/// # Safety
///
/// `data` must be a live handle or null, and `out_buf` must hold `buf_len`
/// writable bytes unless the export refuses them first.
unsafe fn encode_into(data: *const c_void, out_buf: *mut u8, buf_len: i32) -> (StatusCode, i32) {
    let mut len = Slot::new(-1);
    // SAFETY: the caller upholds this function's contract.
    let status = unsafe { acacia_tilemap3d_tile_data_encode(data, out_buf, buf_len, len.out()) };
    (status, len.get())
}

fn encode(data: *const c_void) -> Vec<u8> {
    // SAFETY: the tests pass `data` as a live handle; a zero-length buffer
    // is never written.
    let (status, len) = unsafe { encode_into(data, std::ptr::null_mut(), 0) };
    assert_eq!(status, StatusCode::Ok);
    let mut bytes = vec![0u8; usize::try_from(len).expect("the encoded length is not negative")];
    // SAFETY: `bytes` holds `len` writable bytes.
    let copied = unsafe { encode_into(data, bytes.as_mut_ptr(), len) };
    assert_eq!(copied, (StatusCode::Ok, len));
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

    let decoded = decode(&bytes);
    assert!(!decoded.is_null());
    assert_eq!(data_bounds(decoded), bounds([-1, -1, 0], [4, 3, 6]));
    assert_eq!(data_tile(decoded, IVec3::new(2, -1, 5)), (7, 11));
    assert_eq!(data_tile(decoded, IVec3::new(-1, 1, 0)), (0, 0));
    assert_eq!(data_tile(decoded, IVec3::new(40, 40, 40)), (-1, 0));
    assert_eq!(encode(decoded), bytes);

    // A short buffer receives the length only.
    let mut buf = [0xaau8; 2];
    // SAFETY: `decoded` is a live handle and `buf` holds 2 writable bytes.
    let (status, short) = unsafe { encode_into(decoded, buf.as_mut_ptr(), 2) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!((usize::try_from(short), buf), (Ok(bytes.len()), [0xaa; 2]));

    // SAFETY: both handles are live, and neither is used again.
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
    // SAFETY: `data` is a live handle that nothing else holds.
    let status =
        unsafe { acacia_tilemap3d_tile_data_box_fill(data, p.x, p.y, p.z, s.x, s.y, s.z, 4, 6) };
    assert_eq!(status, StatusCode::Ok);
    let mut count = Slot::new(-1);
    // SAFETY: `data` is a live handle.
    let status = unsafe { acacia_tilemap3d_tile_data_get_used_cell_count(data, count.out()) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(count.get(), 6);
    let mut cells = [[i32::MIN; 3]; 6];
    let mut copied = Slot::new(-1);
    // SAFETY: `data` is a live handle and `cells` holds 6 writable triples.
    let status = unsafe {
        acacia_tilemap3d_tile_data_get_used_cells(
            data,
            cells.as_mut_ptr().cast::<i32>(),
            6,
            copied.out(),
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(copied.get(), 6);
    let mut read: Vec<IVec3> = cells.into_iter().map(IVec3::from_array).collect();
    read.sort_by_key(|c| (c.x, c.y, c.z));
    let mut every: Vec<IVec3> = area.cells().collect();
    every.sort_by_key(|c| (c.x, c.y, c.z));
    assert_eq!(read, every);

    // SAFETY: `data` is a live handle that nothing else holds.
    let status = unsafe { acacia_tilemap3d_tile_data_resize_bounds(data, 1, 0, 0, 1, 1, 3) };
    assert_eq!(status, StatusCode::Ok);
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
    // SAFETY: `data` is a live handle that nothing else holds.
    let status = unsafe { acacia_tilemap3d_tile_data_compress_bounds(data) };
    assert_eq!(status, StatusCode::Ok);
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
    // SAFETY: `data` is a live handle that nothing else holds.
    let status = unsafe { acacia_tilemap3d_tile_data_box_fill(data, 0, 0, 0, -1, 1, 1, 0, 0) };
    assert_eq!(status, StatusCode::InvalidArgument);

    // SAFETY: `data` is a live handle that is not used again.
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
        let (mut cell, mut normal) = (Slot::new([i32::MIN; 3]), Slot::new([i32::MIN; 3]));
        let (mut distance, mut tile) = (Slot::new(f32::NAN), Slot::new(i32::MIN));
        let (mut turn, mut found) = (Slot::new(u8::MAX), Slot::new(u8::MAX));
        // SAFETY: `data` is a live handle.
        let status = unsafe {
            acacia_tilemap3d_tile_data_raycast(
                data,
                ffi(Vec3::splat(0.5)),
                ffi(Vec3::X),
                ffi(cell_size),
                max_distance,
                cell.out(),
                normal.out(),
                distance.out(),
                tile.out(),
                turn.out(),
                found.out(),
            )
        };
        (
            status,
            found.get(),
            IVec3::from_array(cell.get()),
            IVec3::from_array(normal.get()),
            distance.get(),
            tile.get(),
            turn.get(),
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

    // SAFETY: `data` is a live handle that is not used again.
    unsafe { acacia_tilemap3d_tile_data_dispose(data) };
}

#[test]
fn ffi_tile_data_refuses_bad_bytes_and_null_handles() {
    let junk = [0u8, 1, 2, 3];
    assert!(decode(&junk).is_null());
    assert!(!peek_last_error().is_empty());
    // SAFETY: a null pointer with a nonzero length is refused before it is
    // read.
    assert!(unsafe { acacia_tilemap3d_tile_data_decode(std::ptr::null(), 4) }.is_null());
    assert_eq!(peek_last_error(), "bytes_ptr: null pointer with length 4");
    // SAFETY: a negative length is refused before `junk` is read.
    assert!(unsafe { acacia_tilemap3d_tile_data_decode(junk.as_ptr(), -1) }.is_null());
    assert_eq!(peek_last_error(), "bytes_ptr: negative length -1");

    let mut out = Slot::new([0i32; 6]);
    // SAFETY: a null handle is refused before it is read.
    let status = unsafe { acacia_tilemap3d_tile_data_get_cell_bounds(std::ptr::null(), out.out()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        set_data_tile(std::ptr::null_mut(), IVec3::ZERO, 0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "null tile data handle");
    // SAFETY: a null handle is refused before it is read, and a zero-length
    // buffer is never written.
    let (status, _) = unsafe { encode_into(std::ptr::null(), std::ptr::null_mut(), 0) };
    assert_eq!(status, StatusCode::InvalidArgument);

    let data = acacia_tilemap3d_tile_data_new();
    // SAFETY: a null buffer with a nonzero length is refused before it is
    // written.
    let (status, _) = unsafe { encode_into(data, std::ptr::null_mut(), 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_buf: null pointer with length 4");
    let mut cells = [[0i32; 3]; 1];
    let mut count = Slot::new(-1);
    // SAFETY: a negative capacity is refused before `cells` is written.
    let status = unsafe {
        acacia_tilemap3d_tile_data_get_used_cells(
            data,
            cells.as_mut_ptr().cast::<i32>(),
            -1,
            count.out(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_cells: negative length -1");
    // SAFETY: `data` is a live handle.
    let status = unsafe { acacia_tilemap3d_tile_data_get_cell_bounds(data, None) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_bounds: null pointer");

    // SAFETY: `data` is a live handle that is not used again, and disposing
    // null is a no-op.
    unsafe {
        acacia_tilemap3d_tile_data_dispose(data);
        acacia_tilemap3d_tile_data_dispose(std::ptr::null_mut());
    }
}
