//! FFI exports for the managed `TileData` codec: a script-owned tile grid
//! decoded from and encoded to `TileData` asset bytes, edited with the same
//! cell and bounds rules as `Tilemap2D`. Handles are opaque `TileData`
//! boxes; every call but `new`, `decode` and `dispose` fails with
//! `InvalidArgument` on a null handle.

use std::ffi::c_void;

use acacia_scripting_core::abi::{Out, copy_exact, out_slice, required, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};
use glam::IVec2;

use crate::{RectInt, TileCell, TileData};

use super::common::{BoundsOut, bounds_error_status, tile_id_out};

fn into_handle(data: TileData) -> *mut c_void {
    Box::into_raw(Box::new(data)).cast::<c_void>()
}

/// # Safety
///
/// `data` must be null or a live handle from `acacia_tilemap_tile_data_new`
/// or `acacia_tilemap_tile_data_decode`.
unsafe fn tile_data<'a>(data: *const c_void) -> Result<&'a TileData, StatusCode> {
    if data.is_null() {
        set_last_error("null tile data handle");
        return Err(StatusCode::InvalidArgument);
    }
    // SAFETY: `data` is non-null, so the caller's contract makes it a live
    // `TileData` box from `into_handle` that nothing mutates for `'a`.
    Ok(unsafe { &*data.cast::<TileData>() })
}

/// # Safety
///
/// The same contract as [`tile_data`], with no other reference to it alive.
unsafe fn tile_data_mut<'a>(data: *mut c_void) -> Result<&'a mut TileData, StatusCode> {
    if data.is_null() {
        set_last_error("null tile data handle");
        return Err(StatusCode::InvalidArgument);
    }
    // SAFETY: `data` is non-null, so the caller's contract makes it a live
    // `TileData` box from `into_handle` that nothing else reaches for `'a`.
    Ok(unsafe { &mut *data.cast::<TileData>() })
}

/// Allocate an empty `TileData`: empty cell bounds at the origin. Dispose
/// with [`acacia_tilemap_tile_data_dispose`].
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap_tile_data_new() -> *mut c_void {
    into_handle(TileData::default())
}

/// Decode `TileData` asset bytes into a new handle, or return null with the
/// reason as the last error. Dispose with
/// [`acacia_tilemap_tile_data_dispose`].
///
/// # Safety
///
/// `bytes_ptr` must point to `bytes_len` readable bytes; it may be null only
/// when `bytes_len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_decode(
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> *mut c_void {
    // SAFETY: C# passes `bytes_ptr` as `bytes_len` readable bytes, or null
    // with a zero length.
    let bytes = match unsafe { slice(bytes_ptr, bytes_len) } {
        Ok(bytes) => bytes,
        Err(err) => {
            report("bytes_ptr", err);
            return std::ptr::null_mut();
        }
    };
    match TileData::from_bytes(bytes) {
        Ok(data) => into_handle(data),
        Err(err) => {
            set_last_error(&err.to_string());
            std::ptr::null_mut()
        }
    }
}

/// Free a handle from [`acacia_tilemap_tile_data_new`] or
/// [`acacia_tilemap_tile_data_decode`]. A null handle is a no-op.
///
/// # Safety
///
/// `data` must be null or a live handle that is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_dispose(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    // SAFETY: `data` is non-null, so the caller hands back a `TileData` box
    // from `into_handle` exactly once and never uses it again.
    drop(unsafe { Box::from_raw(data.cast::<TileData>()) });
}

/// Encode the tile data as `TileData` asset bytes. `out_len` always
/// receives the encoded length; the bytes are copied into `out_buf` only
/// when `buf_len` is large enough, so callers probe with `buf_len = 0` and
/// retry.
///
/// # Safety
///
/// `data` must be a live handle; `out_buf` must point to at least `buf_len`
/// writable bytes (it may be null only when `buf_len` is 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_encode(
    data: *const c_void,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    let out_len = match required(out_len) {
        Ok(out) => out,
        Err(err) => return report("out_len", err),
    };
    // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null with a
    // zero length.
    let out_buf = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    let data = match unsafe { tile_data(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let bytes = data.to_bytes();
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
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_get_cell_bounds(
    data: *const c_void,
    out_x: Out<'_, i32>,
    out_y: Out<'_, i32>,
    out_width: Out<'_, i32>,
    out_height: Out<'_, i32>,
) -> StatusCode {
    let out = match BoundsOut::new(out_x, out_y, out_width, out_height) {
        Ok(out) => out,
        Err(status) => return status,
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    match unsafe { tile_data(data) } {
        Ok(data) => out.write(data.cell_bounds()),
        Err(status) => status,
    }
}

/// Read the tile id at a cell (`-1` = empty, which every cell outside the
/// bounds is).
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_get_tile(
    data: *const c_void,
    x: i32,
    y: i32,
    out_tile: Out<'_, i32>,
) -> StatusCode {
    let out_tile = match required(out_tile) {
        Ok(out) => out,
        Err(err) => return report("out_tile", err),
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    match unsafe { tile_data(data) } {
        Ok(data) => {
            out_tile.write(tile_id_out(data.get_tile(IVec2::new(x, y))));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Write the tile id at a cell (`-1` clears) as an untransformed cell. A
/// tile outside the bounds grows them to hold the cell. The id is not
/// checked against a tileset: the data names none.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_set_tile(
    data: *mut c_void,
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
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
    let data = match unsafe { tile_data_mut(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    match data.set_tile(IVec2::new(x, y), tile) {
        Ok(_) => StatusCode::Ok,
        Err(err) => bounds_error_status(err),
    }
}

/// Resize the cell bounds to `(x, y, width, height)`, keeping the tiles
/// inside both the old and the new bounds and dropping the rest.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_resize_bounds(
    data: *mut c_void,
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
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
    let data = match unsafe { tile_data_mut(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    match data.resize_bounds(bounds) {
        Ok(_) => StatusCode::Ok,
        Err(err) => bounds_error_status(err),
    }
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty bounds
/// at the origin when none does.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_compress_bounds(data: *mut c_void) -> StatusCode {
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
    let data = match unsafe { tile_data_mut(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    match data.compress_bounds() {
        Ok(_) => StatusCode::Ok,
        Err(err) => bounds_error_status(err),
    }
}
