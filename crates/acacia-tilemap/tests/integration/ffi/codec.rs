//! The managed `TileData` codec over FFI: an opaque handle decoded from and
//! encoded to `TileData` asset bytes, edited with `Tilemap2D`'s cell rules.

use std::ffi::c_void;

use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap::ffi::{
    acacia_tilemap_tile_data_compress_bounds, acacia_tilemap_tile_data_decode,
    acacia_tilemap_tile_data_dispose, acacia_tilemap_tile_data_encode,
    acacia_tilemap_tile_data_get_cell_bounds, acacia_tilemap_tile_data_get_tile,
    acacia_tilemap_tile_data_new, acacia_tilemap_tile_data_resize_bounds,
    acacia_tilemap_tile_data_set_tile,
};
use acacia_tilemap::TileData;

use super::*;

fn data_bounds(data: *const c_void) -> (i32, i32, i32, i32) {
    let (mut x, mut y, mut width, mut height) = (i32::MIN, i32::MIN, -1, -1);
    assert_eq!(
        unsafe {
            acacia_tilemap_tile_data_get_cell_bounds(data, &mut x, &mut y, &mut width, &mut height)
        },
        StatusCode::Ok
    );
    (x, y, width, height)
}

fn data_tile(data: *const c_void, x: i32, y: i32) -> i32 {
    let mut tile = i32::MIN;
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_get_tile(data, x, y, &mut tile) },
        StatusCode::Ok
    );
    tile
}

fn set_data_tile(data: *mut c_void, x: i32, y: i32, tile_id: i32) -> StatusCode {
    unsafe { acacia_tilemap_tile_data_set_tile(data, x, y, tile_id) }
}

fn decode(bytes: &[u8]) -> *mut c_void {
    unsafe { acacia_tilemap_tile_data_decode(bytes.as_ptr(), bytes.len() as i32) }
}

fn encode(data: *const c_void) -> Vec<u8> {
    let mut len = -1;
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_encode(data, std::ptr::null_mut(), 0, &mut len) },
        StatusCode::Ok
    );
    let mut bytes = vec![0u8; len as usize];
    let mut written = -1;
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_encode(data, bytes.as_mut_ptr(), len, &mut written) },
        StatusCode::Ok
    );
    assert_eq!(written, len);
    bytes
}

#[test]
fn ffi_tile_data_edits_encode_to_the_bytes_the_loader_reads() {
    let data = acacia_tilemap_tile_data_new();
    assert!(!data.is_null());
    assert_eq!(data_bounds(data), (0, 0, 0, 0));

    assert_eq!(set_data_tile(data, 2, -1, 7), StatusCode::Ok);
    assert_eq!(set_data_tile(data, -1, 1, 0), StatusCode::Ok);
    assert_eq!(data_bounds(data), (-1, -1, 4, 3));

    let bytes = encode(data);
    let decoded = TileData::from_bytes(&bytes).expect("the codec writes TileData bytes");
    assert_eq!(
        decoded.cell_bounds(),
        RectInt::new(IVec2::new(-1, -1), IVec2::new(4, 3))
    );
    assert_eq!(decoded.get_tile(IVec2::new(2, -1)), TileCell::new(7));
    assert_eq!(decoded.get_tile(IVec2::new(-1, 1)), TileCell::new(0));

    let copy = decode(&bytes);
    assert!(!copy.is_null());
    assert_eq!(data_bounds(copy), (-1, -1, 4, 3));
    assert_eq!(data_tile(copy, 2, -1), 7);
    assert_eq!(data_tile(copy, 0, 0), -1);
    assert_eq!(data_tile(copy, 50, 50), -1);

    assert_eq!(
        unsafe { acacia_tilemap_tile_data_resize_bounds(copy, 0, -1, 3, 1) },
        StatusCode::Ok
    );
    assert_eq!(data_tile(copy, -1, 1), -1);
    assert_eq!(data_tile(copy, 2, -1), 7);
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_compress_bounds(copy) },
        StatusCode::Ok
    );
    assert_eq!(data_bounds(copy), (2, -1, 1, 1));

    unsafe {
        acacia_tilemap_tile_data_dispose(copy);
        acacia_tilemap_tile_data_dispose(data);
    }
}

#[test]
fn ffi_tile_data_keeps_the_flips_of_untouched_cells() {
    let original = TileData::new(
        RectInt::new(IVec2::ZERO, IVec2::new(2, 1)),
        vec![TileCell::transformed(3, true, false, true), TileCell::EMPTY],
    )
    .unwrap();
    let data = decode(&original.to_bytes());
    assert!(!data.is_null());
    assert_eq!(set_data_tile(data, 1, 0, 4), StatusCode::Ok);

    let round = TileData::from_bytes(&encode(data)).unwrap();
    assert_eq!(
        round.get_tile(IVec2::ZERO),
        TileCell::transformed(3, true, false, true)
    );
    assert_eq!(round.get_tile(IVec2::new(1, 0)), TileCell::new(4));

    unsafe { acacia_tilemap_tile_data_dispose(data) };
}

#[test]
fn ffi_tile_data_refuses_bad_bytes_handles_and_arguments() {
    assert!(decode(&[0, 1, 2, 3]).is_null());
    assert!(!peek_last_error().is_empty());
    assert!(unsafe { acacia_tilemap_tile_data_decode(std::ptr::null(), 4) }.is_null());

    let mut tile = 0;
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_get_tile(std::ptr::null(), 0, 0, &mut tile) },
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "null tile data handle");

    let data = acacia_tilemap_tile_data_new();
    assert_eq!(set_data_tile(data, 0, 0, -2), StatusCode::InvalidArgument);
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_resize_bounds(data, 0, 0, -1, 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(set_data_tile(data, 0, 0, 1), StatusCode::Ok);
    assert_eq!(
        set_data_tile(data, i32::MAX, 0, 1),
        StatusCode::InvalidArgument
    );
    assert_eq!(data_bounds(data), (0, 0, 1, 1));

    // A short buffer receives the length and no bytes.
    let (mut short, mut len) = ([0xAAu8; 4], -1);
    assert_eq!(
        unsafe { acacia_tilemap_tile_data_encode(data, short.as_mut_ptr(), 4, &mut len) },
        StatusCode::Ok
    );
    assert!(len > 4, "{len}");
    assert_eq!(short, [0xAA; 4]);

    unsafe {
        acacia_tilemap_tile_data_dispose(data);
        acacia_tilemap_tile_data_dispose(std::ptr::null_mut());
    }
}
