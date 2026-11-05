//! FFI exports for the managed `TileData` codec: a script-owned tile grid
//! decoded from and encoded to `TileData` asset bytes, edited with the same
//! cell and bounds rules as `Tilemap2D`. Handles are opaque `TileData`
//! boxes; every call but `new`, `decode` and `dispose` fails with
//! `InvalidArgument` on a null handle.

use std::ffi::c_void;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;
use glam::IVec2;

use crate::{RectInt, TileCell, TileData};

use super::common::bounds_error_status;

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
    // Safety: the caller passes a live, uniquely owned TileData box.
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
    // Safety: the caller passes a live, uniquely owned TileData box.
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
    if bytes_len < 0 || (bytes_ptr.is_null() && bytes_len != 0) {
        set_last_error("invalid tile data byte buffer");
        return std::ptr::null_mut();
    }
    let bytes = if bytes_len == 0 {
        &[][..]
    } else {
        // Safety: checked non-null above; the caller guarantees the length.
        unsafe { std::slice::from_raw_parts(bytes_ptr, bytes_len as usize) }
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
    // Safety: the caller hands back the uniquely owned box exactly once.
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
/// writable bytes (it may be null only when `buf_len` is 0); `out_len` must
/// be a valid, writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_encode(
    data: *const c_void,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
) -> StatusCode {
    if out_len.is_null() {
        set_last_error("null tile data length output pointer");
        return StatusCode::InvalidArgument;
    }
    if buf_len < 0 || (out_buf.is_null() && buf_len != 0) {
        set_last_error("invalid tile data output buffer");
        return StatusCode::InvalidArgument;
    }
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
    unsafe {
        *out_len = len;
        if buf_len >= len && len > 0 {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
    }
    StatusCode::Ok
}

/// Read the cell bounds: the min cell and the size.
///
/// # Safety
///
/// `data` must be a live handle; `out_x`, `out_y`, `out_width` and
/// `out_height` must be valid, writable `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_get_cell_bounds(
    data: *const c_void,
    out_x: *mut i32,
    out_y: *mut i32,
    out_width: *mut i32,
    out_height: *mut i32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() || out_width.is_null() || out_height.is_null() {
        set_last_error("null bounds output pointer");
        return StatusCode::InvalidArgument;
    }
    let bounds = match unsafe { tile_data(data) } {
        Ok(data) => data.cell_bounds(),
        Err(status) => return status,
    };
    unsafe {
        *out_x = bounds.position().x;
        *out_y = bounds.position().y;
        *out_width = bounds.size().x;
        *out_height = bounds.size().y;
    }
    StatusCode::Ok
}

/// Read the tile id at a cell (`-1` = empty, which every cell outside the
/// bounds is).
///
/// # Safety
///
/// `data` must be a live handle; `out_tile` must be a valid, writable `i32`
/// pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_data_get_tile(
    data: *const c_void,
    x: i32,
    y: i32,
    out_tile: *mut i32,
) -> StatusCode {
    if out_tile.is_null() {
        set_last_error("null tile output pointer");
        return StatusCode::InvalidArgument;
    }
    let tile = match unsafe { tile_data(data) } {
        Ok(data) => data.get_tile(IVec2::new(x, y)),
        Err(status) => return status,
    };
    unsafe {
        *out_tile = tile
            .tile_id()
            .and_then(|id| i32::try_from(id).ok())
            .unwrap_or(-1)
    };
    StatusCode::Ok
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
    let data = match unsafe { tile_data_mut(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    match data.compress_bounds() {
        Ok(_) => StatusCode::Ok,
        Err(err) => bounds_error_status(err),
    }
}
