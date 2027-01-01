//! The managed `TileData2D` codec over FFI: a generational handle decoded from
//! and encoded to `TileData2D` asset bytes, edited with `Tilemap2D`'s cell
//! rules.

use acacia_core::Vector2Int;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap::TileData2D;
use acacia_tilemap::engine::tilemap2d::{tile_data_2d_from_bytes, tile_data_2d_to_bytes};
use acacia_tilemap2d_ffi::{
    acacia_tilemap2d_tile_data_compress_bounds, acacia_tilemap2d_tile_data_decode, acacia_tilemap2d_tile_data_dispose,
    acacia_tilemap2d_tile_data_encode, acacia_tilemap2d_tile_data_get_cell_bounds, acacia_tilemap2d_tile_data_get_tile,
    acacia_tilemap2d_tile_data_new, acacia_tilemap2d_tile_data_resize_bounds, acacia_tilemap2d_tile_data_set_tile,
};

use super::*;

fn data_bounds(data: u64) -> (i32, i32, i32, i32) {
    let [mut x, mut y] = [Slot::new(i32::MIN), Slot::new(i32::MIN)];
    let [mut width, mut height] = [Slot::new(-1), Slot::new(-1)];
    let status = acacia_tilemap2d_tile_data_get_cell_bounds(data, x.out(), y.out(), width.out(), height.out());
    assert_eq!(status, StatusCode::Ok);
    (x.get(), y.get(), width.get(), height.get())
}

fn get_data_tile(data: u64, x: i32, y: i32) -> (StatusCode, i32, u8, u8) {
    let mut tile = Slot::new(i32::MIN);
    let mut flips = Slot::new(u8::MAX);
    let mut tint = Slot::new(u8::MAX);
    let status = acacia_tilemap2d_tile_data_get_tile(data, x, y, tile.out(), flips.out(), tint.out());
    (status, tile.get(), flips.get(), tint.get())
}

/// The cell value at `(x, y)`: its tile id, flip bits and tint.
fn tinted_data_cell(data: u64, x: i32, y: i32) -> (i32, u8, u8) {
    let (status, tile, flips, tint) = get_data_tile(data, x, y);
    assert_eq!(status, StatusCode::Ok);
    (tile, flips, tint)
}

/// The cell value at `(x, y)`, of an untinted cell: its tile id and flip bits.
fn data_cell(data: u64, x: i32, y: i32) -> (i32, u8) {
    let (tile, flips, tint) = tinted_data_cell(data, x, y);
    assert_eq!(tint, 0, "cell ({x}, {y}) holds tile {tile} tinted");
    (tile, flips)
}

/// The tile id at `(x, y)`, of a cell with no flips.
fn data_tile(data: u64, x: i32, y: i32) -> i32 {
    let (tile, flips) = data_cell(data, x, y);
    assert_eq!(flips, 0, "cell ({x}, {y}) holds tile {tile} flipped");
    tile
}

fn decode(bytes: &[u8]) -> u64 {
    let len = i32::try_from(bytes.len()).expect("test bytes fit an i32 length");
    // SAFETY: `bytes` holds `len` readable bytes.
    unsafe { acacia_tilemap2d_tile_data_decode(bytes.as_ptr(), len) }
}

/// Encodes `data` into `buf_len` bytes at `out_buf`, returning the status
/// and the length the export reported.
///
/// # Safety
///
/// `out_buf` must hold `buf_len` writable bytes unless the export refuses
/// them first.
unsafe fn encode_into(data: u64, out_buf: *mut u8, buf_len: i32) -> (StatusCode, i32) {
    let mut len = Slot::new(-1);
    // SAFETY: the caller upholds this function's contract.
    let status = unsafe { acacia_tilemap2d_tile_data_encode(data, out_buf, buf_len, len.out()) };
    (status, len.get())
}

fn encode(data: u64) -> Vec<u8> {
    // SAFETY: a zero-length buffer is never written.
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
    let data = acacia_tilemap2d_tile_data_new();
    assert_ne!(data, 0);
    assert_eq!(data_bounds(data), (0, 0, 0, 0));

    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 2, -1, 7, 0, 0),
        StatusCode::Ok
    );
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, -1, 1, 0, 0, 0),
        StatusCode::Ok
    );
    assert_eq!(data_bounds(data), (-1, -1, 4, 3));

    let bytes = encode(data);
    let decoded = tile_data_2d_from_bytes(&bytes).expect("the codec writes TileData2D bytes");
    assert_eq!(
        decoded.cell_bounds(),
        RectInt::new(Vector2Int::new(-1, -1), Vector2Int::new(4, 3))
    );
    assert_eq!(decoded.get_tile(Vector2Int::new(2, -1)), TileCell2D::new(7));
    assert_eq!(decoded.get_tile(Vector2Int::new(-1, 1)), TileCell2D::new(0));

    let copy = decode(&bytes);
    assert_ne!(copy, 0);
    assert_ne!(copy, data);
    assert_eq!(data_bounds(copy), (-1, -1, 4, 3));
    assert_eq!(data_tile(copy, 2, -1), 7);
    assert_eq!(data_tile(copy, 0, 0), -1);
    assert_eq!(data_tile(copy, 50, 50), -1);

    let status = acacia_tilemap2d_tile_data_resize_bounds(copy, 0, -1, 3, 1);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(data_tile(copy, -1, 1), -1);
    assert_eq!(data_tile(copy, 2, -1), 7);
    assert_eq!(acacia_tilemap2d_tile_data_compress_bounds(copy), StatusCode::Ok);
    assert_eq!(data_bounds(copy), (2, -1, 1, 1));

    acacia_tilemap2d_tile_data_dispose(copy);
    acacia_tilemap2d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_keeps_the_flips_of_untouched_cells() {
    let original = TileData2D::new(
        RectInt::new(Vector2Int::ZERO, Vector2Int::new(2, 1)),
        vec![TileCell2D::transformed(3, true, false, true), TileCell2D::EMPTY],
    )
    .unwrap();
    let data = decode(&tile_data_2d_to_bytes(&original).unwrap());
    assert_ne!(data, 0);
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 1, 0, 4, 0, 0), StatusCode::Ok);
    assert_eq!(data_cell(data, 0, 0), (3, 5));

    let round = tile_data_2d_from_bytes(&encode(data)).unwrap();
    assert_eq!(
        round.get_tile(Vector2Int::ZERO),
        TileCell2D::transformed(3, true, false, true)
    );
    assert_eq!(round.get_tile(Vector2Int::new(1, 0)), TileCell2D::new(4));

    acacia_tilemap2d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_writes_each_flip_and_encodes_it() {
    let data = acacia_tilemap2d_tile_data_new();
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 0, 0, 1, 1, 0), StatusCode::Ok);
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 1, 0, 2, 2, 0), StatusCode::Ok);
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 2, 0, 3, 4, 0), StatusCode::Ok);
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 3, 0, 4, 7, 0), StatusCode::Ok);
    assert_eq!(data_cell(data, 0, 0), (1, 1));
    assert_eq!(data_cell(data, 1, 0), (2, 2));
    assert_eq!(data_cell(data, 2, 0), (3, 4));
    assert_eq!(data_cell(data, 3, 0), (4, 7));
    assert_eq!(data_cell(data, 4, 0), (-1, 0));

    let round = tile_data_2d_from_bytes(&encode(data)).unwrap();
    assert_eq!(
        round.tiles(),
        [
            TileCell2D::transformed(1, true, false, false),
            TileCell2D::transformed(2, false, true, false),
            TileCell2D::transformed(3, false, false, true),
            TileCell2D::transformed(4, true, true, true),
        ]
    );

    // Bits past the three flips, and flips on a clear, are refused and
    // leave the cell as it was.
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 0, 0, 1, 0x10, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "flips 0x10 set bits past the three flips");
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 0, 0, -1, 4, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "an empty cell has no flips");
    assert_eq!(data_cell(data, 0, 0), (1, 1));

    acacia_tilemap2d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_writes_each_tint_and_encodes_it() {
    let data = acacia_tilemap2d_tile_data_new();
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 0, 0, 1, 0, 1), StatusCode::Ok);
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 1, 0, 2, 5, 255),
        StatusCode::Ok
    );
    assert_eq!(tinted_data_cell(data, 0, 0), (1, 0, 1));
    assert_eq!(tinted_data_cell(data, 1, 0), (2, 5, 255));
    assert_eq!(tinted_data_cell(data, 2, 0), (-1, 0, 0));

    let round = tile_data_2d_from_bytes(&encode(data)).unwrap();
    assert_eq!(
        round.tiles(),
        [
            TileCell2D::new(1).with_tint(1),
            TileCell2D::transformed(2, true, false, true).with_tint(255),
        ]
    );

    // A tint on a clear is refused and leaves the cell as it was.
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 0, 0, -1, 0, 3),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "an empty cell has no tint");
    assert_eq!(tinted_data_cell(data, 0, 0), (1, 0, 1));
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 0, 0, -1, 0, 0),
        StatusCode::Ok
    );
    assert_eq!(tinted_data_cell(data, 0, 0), (-1, 0, 0));

    acacia_tilemap2d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_refuses_bad_bytes_handles_and_arguments() {
    assert_eq!(decode(&[0, 1, 2, 3]), 0);
    assert!(!peek_last_error().is_empty());

    let (status, _, _, _) = get_data_tile(0, 0, 0);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "null tile data handle");

    let data = acacia_tilemap2d_tile_data_new();
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 0, 0, -2, 0, 0),
        StatusCode::InvalidArgument
    );
    let status = acacia_tilemap2d_tile_data_resize_bounds(data, 0, 0, -1, 1);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(data, 0, 0, 1, 0, 0), StatusCode::Ok);
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, i32::MAX, 0, 1, 0, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(data_bounds(data), (0, 0, 1, 1));

    // A short buffer receives the length and no bytes.
    let mut short = [0xAAu8; 4];
    // SAFETY: `short` holds 4 writable bytes.
    let (status, len) = unsafe { encode_into(data, short.as_mut_ptr(), 4) };
    assert_eq!(status, StatusCode::Ok);
    assert!(len > 4, "{len}");
    assert_eq!(short, [0xAA; 4]);

    acacia_tilemap2d_tile_data_dispose(data);
    acacia_tilemap2d_tile_data_dispose(0);
}

#[test]
fn ffi_tile_data_refuses_stale_double_freed_and_forged_handles() {
    let data = acacia_tilemap2d_tile_data_new();
    acacia_tilemap2d_tile_data_set_tile(data, 0, 0, 3, 0, 0);
    acacia_tilemap2d_tile_data_dispose(data);

    let (status, _, _, _) = get_data_tile(data, 0, 0);
    assert_eq!(status, StatusCode::InvalidHandle);
    assert_eq!(peek_last_error(), format!("tile data handle {data} is not live"));
    assert_eq!(
        acacia_tilemap2d_tile_data_set_tile(data, 0, 0, 1, 0, 0),
        StatusCode::InvalidHandle
    );
    // SAFETY: a zero-length buffer is never written.
    let (status, _) = unsafe { encode_into(data, std::ptr::null_mut(), 0) };
    assert_eq!(status, StatusCode::InvalidHandle);
    // A second dispose is refused without touching anything.
    acacia_tilemap2d_tile_data_dispose(data);

    let live = acacia_tilemap2d_tile_data_new();
    assert_ne!(live, data, "a handle is never issued twice");
    let forged = live ^ (1 << 32);
    assert_eq!(get_data_tile(forged, 0, 0).0, StatusCode::InvalidHandle);
    acacia_tilemap2d_tile_data_dispose(forged);
    assert_eq!(acacia_tilemap2d_tile_data_set_tile(live, 0, 0, 5, 0, 0), StatusCode::Ok);
    assert_eq!(data_tile(live, 0, 0), 5);
    acacia_tilemap2d_tile_data_dispose(live);
}

#[test]
fn ffi_tile_data_names_the_bad_argument() {
    let junk = [0u8; 4];
    // SAFETY: a null pointer with a nonzero length is refused before it is
    // read.
    let handle = unsafe { acacia_tilemap2d_tile_data_decode(std::ptr::null(), 4) };
    assert_eq!(handle, 0);
    assert_eq!(peek_last_error(), "bytes_ptr: null pointer with length 4");
    // SAFETY: a negative length is refused before `junk` is read.
    let handle = unsafe { acacia_tilemap2d_tile_data_decode(junk.as_ptr(), -1) };
    assert_eq!(handle, 0);
    assert_eq!(peek_last_error(), "bytes_ptr: negative length -1");

    let data = acacia_tilemap2d_tile_data_new();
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
    // SAFETY: `buf` holds 4 writable bytes.
    let status = unsafe { acacia_tilemap2d_tile_data_encode(data, buf.as_mut_ptr(), 4, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_len: null pointer");
    let mut tile = Slot::new(0i32);
    let mut flips = Slot::new(0u8);
    let mut tint = Slot::new(0u8);
    let status = acacia_tilemap2d_tile_data_get_tile(data, 0, 0, Out::null(), flips.out(), tint.out());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_tile: null pointer");
    let status = acacia_tilemap2d_tile_data_get_tile(data, 0, 0, tile.out(), Out::null(), tint.out());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_flips: null pointer");
    let status = acacia_tilemap2d_tile_data_get_tile(data, 0, 0, tile.out(), flips.out(), Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_tint: null pointer");

    acacia_tilemap2d_tile_data_dispose(data);
}
