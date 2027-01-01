//! FFI exports for the managed `TileData2D` codec: a script-owned tile grid
//! decoded from and encoded to `TileData2D` asset bytes, edited with the same
//! cell and bounds rules as `Tilemap2D`. Handles are generational `u64` ids;
//! every call but `new`, `decode` and `dispose` fails with `InvalidArgument`
//! on id `0` and `InvalidHandle` on an id that is not live.

use acacia_core::{RectInt, Vector2Int};
use acacia_ffi_abi::Out;
use acacia_ffi_abi::SyncHandleTable;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::binary_codec::{decode_handle, encode_handle};
use acacia_tilemap::TileData2D;
use glam::IVec2;

use crate::common::{BoundsOut, TileOut, bounds_error_status, cell_from, unchecked_tile_id};

static TILE_DATA: SyncHandleTable<TileData2D> = SyncHandleTable::new();

/// Allocate an empty `TileData2D`: empty cell bounds at the origin. Returns
/// its handle, or `0` with the reason as the last error. Dispose with
/// [`acacia_tilemap2d_tile_data_dispose`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_new() -> u64 {
    acacia_ffi_abi::guard(|| TILE_DATA.insert_or_error(TileData2D::default(), "every tile data handle is in use"))
}

/// Decode `TileData2D` asset bytes into a new handle, or return `0` with the
/// reason as the last error. Dispose with
/// [`acacia_tilemap2d_tile_data_dispose`].
///
/// # Safety
///
/// `bytes_ptr` must point to `bytes_len` readable bytes; it may be null only
/// when `bytes_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_tile_data_decode(bytes_ptr: *const u8, bytes_len: i32) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `bytes_ptr` as `bytes_len` readable bytes, or null
        // with a zero length.
        unsafe {
            decode_handle(
                &TILE_DATA,
                "every tile data handle is in use",
                bytes_ptr,
                bytes_len,
                acacia_tilemap::engine::tilemap2d::tile_data_2d_from_bytes,
            )
        }
    })
}

/// Free a handle from [`acacia_tilemap2d_tile_data_new`] or
/// [`acacia_tilemap2d_tile_data_decode`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_dispose(data: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = TILE_DATA.remove(data);
    })
}

/// Encode the tile data as `TileData2D` asset bytes. `out_len` always
/// receives the encoded length; the bytes are copied into `out_buf` only
/// when `buf_len` is large enough, so callers probe with `buf_len = 0` and
/// retry.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes (it may be null
/// only when `buf_len` is 0).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap2d_tile_data_encode(
    data: u64,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null with a
        // zero length.
        unsafe {
            encode_handle(&TILE_DATA, data, "tile data", out_buf, buf_len, out_len, |d| {
                acacia_tilemap::engine::tilemap2d::tile_data_2d_to_bytes(d)
            })
        }
    })
}

/// Read the cell bounds: the min cell and the size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_get_cell_bounds(
    data: u64,
    out_x: Out<'_, i32>,
    out_y: Out<'_, i32>,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match BoundsOut::new(out_x, out_y, out_width, out_height) {
            Ok(out) => out,
            Err(status) => return status,
        };
        match TILE_DATA.with_checked(data, "tile data", |data| data.cell_bounds()) {
            Ok(bounds) => out.write(bounds),
            Err(err) => err.into(),
        }
    })
}

/// Read the cell value: the tile id (`-1` = empty, which every cell outside
/// the bounds is), its flip bits (horizontal 1, vertical 2, diagonal 4) and
/// its tint palette index (both `0` for an empty cell).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_get_tile(
    data: u64,
    x: i32,
    y: i32,
    out_tile: Out<'_, i32>,
    out_flips: Out<'_, u8>,
    out_tint: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let out = match TileOut::new(out_tile, out_flips, out_tint) {
            Ok(out) => out,
            Err(status) => return status,
        };
        match TILE_DATA.with_checked(data, "tile data", |data| data.get_tile(IVec2::new(x, y))) {
            Ok(tile) => out.write(tile),
            Err(err) => err.into(),
        }
    })
}

/// Write the tile id at a cell (`-1` clears) with its flip bits (horizontal
/// 1, vertical 2, diagonal 4) and its tint palette index (a clear takes `0`
/// for both). A tile outside the bounds grows them to hold the cell. The id
/// is not checked against a tileset: the data names none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_set_tile(
    data: u64,
    x: i32,
    y: i32,
    tile_id: i32,
    flips: u8,
    tint: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let tile = match cell_from(tile_id, flips, tint, unchecked_tile_id) {
            Ok(tile) => tile,
            Err(status) => return status,
        };
        match TILE_DATA.with_mut_checked(data, "tile data", |data| data.set_tile(IVec2::new(x, y), tile)) {
            Ok(Ok(_)) => StatusCode::Ok,
            Ok(Err(err)) => bounds_error_status(err),
            Err(err) => err.into(),
        }
    })
}

/// Resize the cell bounds to `(x, y, width, height)`, keeping the tiles
/// inside both the old and the new bounds and dropping the rest.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_resize_bounds(
    data: u64,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(bounds) = RectInt::try_new(Vector2Int::new(x, y), Vector2Int::new(width, height)) else {
            set_last_error(&format!("bounds ({x}, {y}, {width}, {height}) are not representable"));
            return StatusCode::InvalidArgument;
        };
        match TILE_DATA.with_mut_checked(data, "tile data", |data| data.resize_bounds(bounds)) {
            Ok(Ok(_)) => StatusCode::Ok,
            Ok(Err(err)) => bounds_error_status(err),
            Err(err) => err.into(),
        }
    })
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty bounds
/// at the origin when none does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap2d_tile_data_compress_bounds(data: u64) -> StatusCode {
    acacia_ffi_abi::guard(
        || match TILE_DATA.with_mut_checked(data, "tile data", TileData2D::compress_bounds) {
            Ok(Ok(_)) => StatusCode::Ok,
            Ok(Err(err)) => bounds_error_status(err),
            Err(err) => err.into(),
        },
    )
}
