//! The managed `TileData` codec over FFI: an opaque handle decoded from and
//! encoded to `TileData` asset bytes, edited with `Tilemap2D`'s cell rules.

use std::ffi::c_void;

use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap::TileData;
use acacia_tilemap::ffi::{
    acacia_tilemap_tile_data_compress_bounds, acacia_tilemap_tile_data_decode,
    acacia_tilemap_tile_data_dispose, acacia_tilemap_tile_data_encode,
    acacia_tilemap_tile_data_get_cell_bounds, acacia_tilemap_tile_data_get_tile,
    acacia_tilemap_tile_data_new, acacia_tilemap_tile_data_resize_bounds,
    acacia_tilemap_tile_data_set_tile,
};

use super::*;

fn data_bounds(data: *const c_void) -> (i32, i32, i32, i32) {
    let [mut x, mut y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
    let [mut width, mut height] = [Slot::new(-1), Slot::new(-1)];
    // SAFETY: the tests pass `data` as a live handle.
    let status = unsafe {
        acacia_tilemap_tile_data_get_cell_bounds(data, x.out(), y.out(), width.out(), height.out())
    };
    assert_eq!(status, StatusCode::Ok);
    (x.get(), y.get(), width.get(), height.get())
}

fn data_tile(data: *const c_void, x: i32, y: i32) -> i32 {
    let mut tile = Slot::new(i32::MIN);
    // SAFETY: the tests pass `data` as a live handle.
    let status = unsafe { acacia_tilemap_tile_data_get_tile(data, x, y, tile.out()) };
    assert_eq!(status, StatusCode::Ok);
    tile.get()
}

fn set_data_tile(data: *mut c_void, x: i32, y: i32, tile_id: i32) -> StatusCode {
    // SAFETY: the tests pass `data` as a live handle that nothing else holds.
    unsafe { acacia_tilemap_tile_data_set_tile(data, x, y, tile_id) }
}

fn decode(bytes: &[u8]) -> *mut c_void {
    let len = i32::try_from(bytes.len()).expect("test bytes fit an i32 length");
    // SAFETY: `bytes` holds `len` readable bytes.
    unsafe { acacia_tilemap_tile_data_decode(bytes.as_ptr(), len) }
}

/// Encodes `data` into `buf_len` bytes at `out_buf`, returning the status
/// and the length the export reported.
///
/// # Safety
///
/// `data` must be a live handle, and `out_buf` must hold `buf_len`
/// writable bytes unless the export refuses them first.
unsafe fn encode_into(data: *const c_void, out_buf: *mut u8, buf_len: i32) -> (StatusCode, i32) {
    let mut len = Slot::new(-1);
    // SAFETY: the caller upholds this function's contract.
    let status = unsafe { acacia_tilemap_tile_data_encode(data, out_buf, buf_len, len.out()) };
    (status, len.get())
}

fn encode(data: *const c_void) -> Vec<u8> {
    // SAFETY: the tests pass `data` as a live handle; a zero-length buffer
    // is never written.
    let (status, len) = unsafe { encode_into(data, std::ptr::null_mut(), 0) };
    assert_eq!(status, StatusCode::Ok);
    let mut bytes = vec![0u8; usize::try_from(len).expect("the encoded length is not negative")];
    // SAFETY: `bytes` holds `len` writable bytes.
    let written = unsafe { encode_into(data, bytes.as_mut_ptr(), len) };
    assert_eq!(written, (StatusCode::Ok, len));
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

    // SAFETY: `copy` is a live handle that nothing else holds.
    let status = unsafe { acacia_tilemap_tile_data_resize_bounds(copy, 0, -1, 3, 1) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(data_tile(copy, -1, 1), -1);
    assert_eq!(data_tile(copy, 2, -1), 7);
    // SAFETY: `copy` is a live handle that nothing else holds.
    let status = unsafe { acacia_tilemap_tile_data_compress_bounds(copy) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(data_bounds(copy), (2, -1, 1, 1));

    // SAFETY: both handles are live, and neither is used again.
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

    // SAFETY: `data` is a live handle that is not used again.
    unsafe { acacia_tilemap_tile_data_dispose(data) };
}

#[test]
fn ffi_tile_data_refuses_bad_bytes_handles_and_arguments() {
    assert!(decode(&[0, 1, 2, 3]).is_null());
    assert!(!peek_last_error().is_empty());

    let mut tile = Slot::new(0);
    // SAFETY: a null handle is refused before it is read.
    let status = unsafe { acacia_tilemap_tile_data_get_tile(std::ptr::null(), 0, 0, tile.out()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "null tile data handle");

    let data = acacia_tilemap_tile_data_new();
    assert_eq!(set_data_tile(data, 0, 0, -2), StatusCode::InvalidArgument);
    // SAFETY: `data` is a live handle that nothing else holds.
    let status = unsafe { acacia_tilemap_tile_data_resize_bounds(data, 0, 0, -1, 1) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(set_data_tile(data, 0, 0, 1), StatusCode::Ok);
    assert_eq!(
        set_data_tile(data, i32::MAX, 0, 1),
        StatusCode::InvalidArgument
    );
    assert_eq!(data_bounds(data), (0, 0, 1, 1));

    // A short buffer receives the length and no bytes.
    let mut short = [0xAAu8; 4];
    // SAFETY: `data` is a live handle and `short` holds 4 writable bytes.
    let (status, len) = unsafe { encode_into(data, short.as_mut_ptr(), 4) };
    assert_eq!(status, StatusCode::Ok);
    assert!(len > 4, "{len}");
    assert_eq!(short, [0xAA; 4]);

    // SAFETY: `data` is a live handle that is not used again, and a null
    // handle is ignored.
    unsafe {
        acacia_tilemap_tile_data_dispose(data);
        acacia_tilemap_tile_data_dispose(std::ptr::null_mut());
    }
}

#[test]
fn ffi_tile_data_names_the_bad_argument() {
    let junk = [0u8; 4];
    // SAFETY: a null pointer with a nonzero length is refused before it is
    // read.
    assert!(unsafe { acacia_tilemap_tile_data_decode(std::ptr::null(), 4) }.is_null());
    assert_eq!(peek_last_error(), "bytes_ptr: null pointer with length 4");
    // SAFETY: a negative length is refused before `junk` is read.
    assert!(unsafe { acacia_tilemap_tile_data_decode(junk.as_ptr(), -1) }.is_null());
    assert_eq!(peek_last_error(), "bytes_ptr: negative length -1");

    let data = acacia_tilemap_tile_data_new();
    let mut buf = [0u8; 4];
    // SAFETY: a null buffer with a nonzero length is refused before it is
    // written.
    let (status, _) = unsafe { encode_into(data, std::ptr::null_mut(), 4) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_buf: null pointer with length 4");
    // SAFETY: a negative length is refused before `buf` is written.
    let (status, _) = unsafe { encode_into(data, buf.as_mut_ptr(), -1) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_buf: negative length -1");
    // SAFETY: `data` is a live handle and `buf` holds 4 writable bytes.
    let status = unsafe { acacia_tilemap_tile_data_encode(data, buf.as_mut_ptr(), 4, None) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_len: null pointer");
    // SAFETY: `data` is a live handle.
    let status = unsafe { acacia_tilemap_tile_data_get_tile(data, 0, 0, None) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_tile: null pointer");

    // SAFETY: `data` is a live handle that is not used again.
    unsafe { acacia_tilemap_tile_data_dispose(data) };
}
