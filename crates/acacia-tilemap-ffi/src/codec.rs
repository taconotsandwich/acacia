//! FFI exports for the managed `TileData` codec: a script-owned tile grid
//! decoded from and encoded to `TileData` asset bytes, edited with the same
//! cell and bounds rules as `Tilemap2D`. Handles are generational `u64` ids;
//! every call but `new`, `decode` and `dispose` fails with `InvalidArgument`
//! on id `0` and `InvalidHandle` on an id that is not live.

use acacia_scripting_core::abi::{ArgError, Out, copy_exact, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use acacia_tilemap::{RectInt, TileCell, TileData};
use glam::IVec2;

use crate::TileDataTable;
use crate::common::{BoundsOut, bounds_error_status, tile_id_out};

static TILE_DATA: TileDataTable<TileData> = TileDataTable::new();

/// Allocate an empty `TileData`: empty cell bounds at the origin. Returns
/// its handle, or `0` with the reason as the last error. Dispose with
/// [`acacia_tilemap_tile_data_dispose`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_new() -> u64 {
    TILE_DATA.insert(TileData::default())
}

/// Decode `TileData` asset bytes into a new handle, or return `0` with the
/// reason as the last error. Dispose with
/// [`acacia_tilemap_tile_data_dispose`].
///
/// # Safety
///
/// `bytes_ptr` must point to `bytes_len` readable bytes; it may be null only
/// when `bytes_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_decode(
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u64 {
    // SAFETY: C# passes `bytes_ptr` as `bytes_len` readable bytes, or null
    // with a zero length.
    let bytes = match unsafe { slice(bytes_ptr, bytes_len) } {
        Ok(bytes) => bytes,
        Err(err) => {
            report("bytes_ptr", err);
            return 0;
        }
    };
    match TileData::from_bytes(bytes) {
        Ok(data) => TILE_DATA.insert(data),
        Err(err) => {
            set_last_error(&err.to_string());
            0
        }
    }
}

/// Free a handle from [`acacia_tilemap_tile_data_new`] or
/// [`acacia_tilemap_tile_data_decode`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_dispose(data: u64) {
    TILE_DATA.remove(data);
}

/// Encode the tile data as `TileData` asset bytes. `out_len` always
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
pub unsafe extern "C" fn acacia_tilemap_tile_data_encode(
    data: u64,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null with a
    // zero length.
    let out_buf = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
    let bytes = match TILE_DATA.with(data, |data| data.to_bytes()) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(error)) => {
            set_last_error(&format!("tile data cannot be encoded: {error}"));
            return StatusCode::InternalError;
        }
        Err(status) => return status,
    };
    let Ok(len) = i32::try_from(bytes.len()) else {
        set_last_error(&format!(
            "encoded tile data is {} bytes, more than an i32 length holds",
            bytes.len()
        ));
        return StatusCode::InvalidArgument;
    };
    out_len.write(len);
    let _ = copy_exact(out_buf, &bytes);
    StatusCode::Ok
}

/// Read the cell bounds: the min cell and the size.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_get_cell_bounds(
    data: u64,
    out_x: Out<'_, i32>,
    out_y: Out<'_, i32>,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
) -> StatusCode {
    let out = match BoundsOut::new(out_x, out_y, out_width, out_height) {
        Ok(out) => out,
        Err(status) => return status,
    };
    match TILE_DATA.with(data, |data| data.cell_bounds()) {
        Ok(bounds) => out.write(bounds),
        Err(status) => status,
    }
}

/// Read the tile id at a cell (`-1` = empty, which every cell outside the
/// bounds is).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_get_tile(
    data: u64,
    x: i32,
    y: i32,
    out_tile: Out<'_, i32>,
) -> StatusCode {
    if out_tile.is_null() {
        return report("out_tile", ArgError::Null { len: None });
    }
    match TILE_DATA.with(data, |data| data.get_tile(IVec2::new(x, y))) {
        Ok(tile) => {
            out_tile.write(tile_id_out(tile));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Write the tile id at a cell (`-1` clears) as an untransformed cell. A
/// tile outside the bounds grows them to hold the cell. The id is not
/// checked against a tileset: the data names none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_set_tile(
    data: u64,
    x: i32,
    y: i32,
    tile_id: i32,
) -> StatusCode {
    let tile = match tile_id {
        -1 => TileCell::EMPTY,
        id if id >= 0 => TileCell::new(id as u32),
        _ => {
            set_last_error(&format!("tile id {tile_id} is neither -1 nor an index"));
            return StatusCode::InvalidArgument;
        }
    };
    match TILE_DATA.with(data, |data| data.set_tile(IVec2::new(x, y), tile)) {
        Ok(Ok(_)) => StatusCode::Ok,
        Ok(Err(err)) => bounds_error_status(err),
        Err(status) => status,
    }
}

/// Resize the cell bounds to `(x, y, width, height)`, keeping the tiles
/// inside both the old and the new bounds and dropping the rest.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_resize_bounds(
    data: u64,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> StatusCode {
    let Some(bounds) = RectInt::try_new(IVec2::new(x, y), IVec2::new(width, height)) else {
        set_last_error(&format!(
            "bounds ({x}, {y}, {width}, {height}) are not representable"
        ));
        return StatusCode::InvalidArgument;
    };
    match TILE_DATA.with(data, |data| data.resize_bounds(bounds)) {
        Ok(Ok(_)) => StatusCode::Ok,
        Ok(Err(err)) => bounds_error_status(err),
        Err(status) => status,
    }
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty bounds
/// at the origin when none does.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_compress_bounds(data: u64) -> StatusCode {
    match TILE_DATA.with(data, TileData::compress_bounds) {
        Ok(Ok(_)) => StatusCode::Ok,
        Ok(Err(err)) => bounds_error_status(err),
        Err(status) => status,
    }
}
