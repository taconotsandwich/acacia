//! The managed `TileData3D` codec over FFI: a generational handle decoded
//! from and encoded to `TileData3D` asset bytes, edited with `Tilemap3D`'s
//! cell rules.

use acacia_core::Vector3Int;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_tilemap3d_ffi::{
    acacia_tilemap3d_tile_data_box_fill, acacia_tilemap3d_tile_data_compress_bounds, acacia_tilemap3d_tile_data_decode,
    acacia_tilemap3d_tile_data_dispose, acacia_tilemap3d_tile_data_encode, acacia_tilemap3d_tile_data_get_cell_bounds,
    acacia_tilemap3d_tile_data_get_tile, acacia_tilemap3d_tile_data_get_used_cell_count,
    acacia_tilemap3d_tile_data_get_used_cells, acacia_tilemap3d_tile_data_new, acacia_tilemap3d_tile_data_raycast,
    acacia_tilemap3d_tile_data_resize_bounds, acacia_tilemap3d_tile_data_set_tile,
};

use super::*;

fn data_bounds(data: u64) -> BoundsInt {
    let mut out = Slot::new([i32::MIN; 6]);
    let status = acacia_tilemap3d_tile_data_get_cell_bounds(data, out.out());
    assert_eq!(status, StatusCode::Ok);
    let [x, y, z, width, height, depth] = out.get();
    BoundsInt::new(Vector3Int::new(x, y, z), Vector3Int::new(width, height, depth))
}

fn get_data_tile(data: u64, cell: Vector3Int) -> (StatusCode, i32, u8) {
    let (mut tile, mut turn) = (Slot::new(i32::MIN), Slot::new(u8::MAX));
    let status = acacia_tilemap3d_tile_data_get_tile(data, cell.x, cell.y, cell.z, tile.out(), turn.out());
    (status, tile.get(), turn.get())
}

fn data_tile(data: u64, cell: Vector3Int) -> (i32, u8) {
    let (status, tile, turn) = get_data_tile(data, cell);
    assert_eq!(status, StatusCode::Ok);
    (tile, turn)
}

fn set_data_tile(data: u64, cell: Vector3Int, tile_id: i32, turn: u8) -> StatusCode {
    acacia_tilemap3d_tile_data_set_tile(data, cell.x, cell.y, cell.z, tile_id, turn)
}

fn decode(bytes: &[u8]) -> u64 {
    let len = i32::try_from(bytes.len()).expect("test bytes fit an i32 length");
    // SAFETY: `bytes` holds `len` readable bytes.
    unsafe { acacia_tilemap3d_tile_data_decode(bytes.as_ptr(), len) }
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
    let status = unsafe { acacia_tilemap3d_tile_data_encode(data, out_buf, buf_len, len.out()) };
    (status, len.get())
}

fn encode(data: u64) -> Vec<u8> {
    // SAFETY: a zero-length buffer is never written.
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
    assert_eq!(set_data_tile(data, Vector3Int::new(2, -1, 5), 7, 11), StatusCode::Ok);
    assert_eq!(set_data_tile(data, Vector3Int::new(-1, 1, 0), 0, 0), StatusCode::Ok);
    assert_eq!(data_bounds(data), bounds([-1, -1, 0], [4, 3, 6]));

    let bytes = encode(data);
    // The bytes are the asset payload the importer and loader read.
    let parsed = acacia_tilemap3d::engine::tile_data_3d_from_bytes(&bytes).expect("canonical bytes");
    assert_eq!(
        parsed.get_tile(Vector3Int::new(2, -1, 5)),
        TileCell3D::new(7, orientation(11))
    );

    let decoded = decode(&bytes);
    assert_ne!(decoded, 0);
    assert_eq!(data_bounds(decoded), bounds([-1, -1, 0], [4, 3, 6]));
    assert_eq!(data_tile(decoded, Vector3Int::new(2, -1, 5)), (7, 11));
    assert_eq!(data_tile(decoded, Vector3Int::new(-1, 1, 0)), (0, 0));
    assert_eq!(data_tile(decoded, Vector3Int::new(40, 40, 40)), (-1, 0));
    assert_eq!(encode(decoded), bytes);

    // A short buffer receives the length only.
    let mut buf = [0xaau8; 2];
    // SAFETY: `buf` holds 2 writable bytes.
    let (status, short) = unsafe { encode_into(decoded, buf.as_mut_ptr(), 2) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!((usize::try_from(short), buf), (Ok(bytes.len()), [0xaa; 2]));

    acacia_tilemap3d_tile_data_dispose(decoded);
    acacia_tilemap3d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_edits_follow_the_tilemap_rules() {
    let data = acacia_tilemap3d_tile_data_new();
    let area = bounds([0, 0, 0], [2, 1, 3]);
    let (p, s) = (area.position(), area.size());
    let status = acacia_tilemap3d_tile_data_box_fill(data, p.x, p.y, p.z, s.x, s.y, s.z, 4, 6);
    assert_eq!(status, StatusCode::Ok);
    let mut count = Slot::new(-1);
    let status = acacia_tilemap3d_tile_data_get_used_cell_count(data, count.out());
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(count.get(), 6);
    let mut cells = [[i32::MIN; 3]; 6];
    let mut copied = Slot::new(-1);
    // SAFETY: `cells` holds 6 writable triples.
    let status =
        unsafe { acacia_tilemap3d_tile_data_get_used_cells(data, cells.as_mut_ptr().cast::<i32>(), 6, copied.out()) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(copied.get(), 6);
    let mut read: Vec<Vector3Int> = cells.into_iter().map(Vector3Int::from_array).collect();
    read.sort_by_key(|c| (c.x, c.y, c.z));
    let mut every: Vec<Vector3Int> = area.cells().collect();
    every.sort_by_key(|c| (c.x, c.y, c.z));
    assert_eq!(read, every);

    let status = acacia_tilemap3d_tile_data_resize_bounds(data, 1, 0, 0, 1, 1, 3);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(data_tile(data, Vector3Int::new(0, 0, 0)), (-1, 0));
    assert_eq!(data_tile(data, Vector3Int::new(1, 0, 2)), (4, 6));
    assert_eq!(set_data_tile(data, Vector3Int::new(1, 0, 0), -1, 0), StatusCode::Ok);
    assert_eq!(set_data_tile(data, Vector3Int::new(1, 0, 1), -1, 0), StatusCode::Ok);
    assert_eq!(acacia_tilemap3d_tile_data_compress_bounds(data), StatusCode::Ok);
    assert_eq!(data_bounds(data), bounds([1, 0, 2], [1, 1, 1]));

    // Codec handles carry no tileset, so any id is a tile; -1 clears, and
    // other negatives, orientations from 24 and bad boxes are refused.
    assert_eq!(set_data_tile(data, Vector3Int::ZERO, 90_000, 0), StatusCode::Ok);
    assert_eq!(
        set_data_tile(data, Vector3Int::ZERO, -2, 0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_data_tile(data, Vector3Int::ZERO, 0, 24),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        set_data_tile(data, Vector3Int::new(i32::MAX, 0, 0), 0, 0),
        StatusCode::InvalidArgument
    );
    let status = acacia_tilemap3d_tile_data_box_fill(data, 0, 0, 0, -1, 1, 1, 0, 0);
    assert_eq!(status, StatusCode::InvalidArgument);

    acacia_tilemap3d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_fill_whose_chunks_cannot_be_allocated_is_an_internal_error() {
    let data = acacia_tilemap3d_tile_data_new();
    assert_eq!(set_data_tile(data, Vector3Int::new(1, 2, 3), 5, 0), StatusCode::Ok);
    let start = -(1 << 30);
    let status = acacia_tilemap3d_tile_data_box_fill(data, start, start, start, i32::MAX, i32::MAX, i32::MAX, 4, 0);
    assert_eq!(status, StatusCode::InternalError);
    assert!(
        peek_last_error().contains("cannot allocate the chunks"),
        "{}",
        peek_last_error()
    );
    assert_eq!(data_bounds(data), bounds([1, 2, 3], [1, 1, 1]));
    assert_eq!(data_tile(data, Vector3Int::new(1, 2, 3)), (5, 0));

    acacia_tilemap3d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_raycast_walks_local_cells() {
    let data = acacia_tilemap3d_tile_data_new();
    assert_eq!(set_data_tile(data, Vector3Int::new(5, 0, 0), 3, 9), StatusCode::Ok);

    let cast = |cell_size: Vector3, max_distance: f32| {
        let (mut cell, mut normal) = (Slot::new([i32::MIN; 3]), Slot::new([i32::MIN; 3]));
        let (mut distance, mut tile) = (Slot::new(f32::NAN), Slot::new(i32::MIN));
        let (mut turn, mut found) = (Slot::new(u8::MAX), Slot::new(u8::MAX));
        let status = acacia_tilemap3d_tile_data_raycast(
            data,
            ffi(Vector3::splat(0.5)),
            ffi(Vector3::UNIT_X),
            ffi(cell_size),
            max_distance,
            cell.out(),
            normal.out(),
            distance.out(),
            tile.out(),
            turn.out(),
            found.out(),
        );
        (
            status,
            found.get(),
            Vector3Int::from_array(cell.get()),
            Vector3Int::from_array(normal.get()),
            distance.get(),
            tile.get(),
            turn.get(),
        )
    };

    let (status, found, cell, normal, distance, tile, turn) = cast(Vector3::ONE, 10.0);
    assert_eq!((status, found), (StatusCode::Ok, 1));
    assert_eq!(
        (cell, normal, tile, turn),
        (Vector3Int::new(5, 0, 0), -Vector3Int::RIGHT, 3, 9)
    );
    assert!((distance - 4.5).abs() < 1e-4, "{distance}");
    assert_eq!(cast(Vector3::ONE, 4.4).1, 0);
    // Cells of two units put the tile at x = 10, past reach.
    assert_eq!(cast(Vector3::splat(2.0), 8.5).1, 0);
    assert_eq!(cast(Vector3::ONE, -1.0).0, StatusCode::InvalidArgument);
    assert_eq!(cast(Vector3::splat(f32::NAN), 1.0).0, StatusCode::InvalidArgument);

    acacia_tilemap3d_tile_data_dispose(data);
}

#[test]
fn ffi_tile_data_refuses_bad_bytes_and_null_handles() {
    let junk = [0u8, 1, 2, 3];
    assert_eq!(decode(&junk), 0);
    assert!(!peek_last_error().is_empty());
    // SAFETY: a null pointer with a nonzero length is refused before it is
    // read.
    let handle = unsafe { acacia_tilemap3d_tile_data_decode(std::ptr::null(), 4) };
    assert_eq!(handle, 0);
    assert_eq!(peek_last_error(), "bytes_ptr: null pointer with length 4");
    // SAFETY: a negative length is refused before `junk` is read.
    let handle = unsafe { acacia_tilemap3d_tile_data_decode(junk.as_ptr(), -1) };
    assert_eq!(handle, 0);
    assert_eq!(peek_last_error(), "bytes_ptr: negative length -1");

    let mut out = Slot::new([0i32; 6]);
    let status = acacia_tilemap3d_tile_data_get_cell_bounds(0, out.out());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(set_data_tile(0, Vector3Int::ZERO, 0, 0), StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "null tile data handle");
    // SAFETY: a zero-length buffer is never written.
    let (status, _) = unsafe { encode_into(0, std::ptr::null_mut(), 0) };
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
    let status =
        unsafe { acacia_tilemap3d_tile_data_get_used_cells(data, cells.as_mut_ptr().cast::<i32>(), -1, count.out()) };
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_cells: negative length -1");
    let status = acacia_tilemap3d_tile_data_get_cell_bounds(data, Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "out_bounds: null pointer");

    acacia_tilemap3d_tile_data_dispose(data);
    acacia_tilemap3d_tile_data_dispose(0);
}

#[test]
fn ffi_tile_data_refuses_stale_double_freed_and_forged_handles() {
    let data = acacia_tilemap3d_tile_data_new();
    assert_eq!(set_data_tile(data, Vector3Int::ZERO, 3, 0), StatusCode::Ok);
    acacia_tilemap3d_tile_data_dispose(data);

    assert_eq!(get_data_tile(data, Vector3Int::ZERO).0, StatusCode::InvalidHandle);
    assert_eq!(peek_last_error(), format!("tile data handle {data} is not live"));
    assert_eq!(set_data_tile(data, Vector3Int::ZERO, 1, 0), StatusCode::InvalidHandle);
    let mut count = Slot::new(-1);
    let status = acacia_tilemap3d_tile_data_get_used_cell_count(data, count.out());
    assert_eq!(status, StatusCode::InvalidHandle);
    // A second dispose is refused without touching anything.
    acacia_tilemap3d_tile_data_dispose(data);

    let live = acacia_tilemap3d_tile_data_new();
    assert_ne!(live, data, "a handle is never issued twice");
    let forged = live ^ (1 << 32);
    assert_eq!(get_data_tile(forged, Vector3Int::ZERO).0, StatusCode::InvalidHandle);
    acacia_tilemap3d_tile_data_dispose(forged);
    assert_eq!(set_data_tile(live, Vector3Int::ZERO, 5, 2), StatusCode::Ok);
    assert_eq!(data_tile(live, Vector3Int::ZERO), (5, 2));
    acacia_tilemap3d_tile_data_dispose(live);
}
