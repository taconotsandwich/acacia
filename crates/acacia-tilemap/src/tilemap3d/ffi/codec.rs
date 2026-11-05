//! FFI exports for the managed `TileData3D` codec: a script-owned sparse
//! grid decoded from and encoded to `TileData3D` asset bytes, edited with
//! the same cell and bounds rules as `Tilemap3D`. Handles are opaque
//! `TileData3D` boxes; every call but `new`, `decode` and `dispose` fails
//! with `InvalidArgument` on a null handle.

use std::ffi::c_void;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::IVec3;

use crate::tilemap3d::TileData3D;

use super::common::{
    bounds_status, check_cell_buffer, checked_bounds, finite, unchecked_cell, write_bounds,
    write_cells, write_tile, HitOutputs,
};

fn into_handle(data: TileData3D) -> *mut c_void {
    Box::into_raw(Box::new(data)).cast::<c_void>()
}

/// # Safety
///
/// `data` must be null or a live handle from
/// `acacia_tilemap3d_tile_data_new` or `acacia_tilemap3d_tile_data_decode`.
unsafe fn tile_data<'a>(data: *const c_void) -> Result<&'a TileData3D, StatusCode> {
    if data.is_null() {
        set_last_error("null tile data handle");
        return Err(StatusCode::InvalidArgument);
    }
    // Safety: the caller passes a live, uniquely owned TileData3D box.
    Ok(unsafe { &*data.cast::<TileData3D>() })
}

/// # Safety
///
/// The same contract as [`tile_data`], with no other reference to it alive.
unsafe fn tile_data_mut<'a>(data: *mut c_void) -> Result<&'a mut TileData3D, StatusCode> {
    if data.is_null() {
        set_last_error("null tile data handle");
        return Err(StatusCode::InvalidArgument);
    }
    // Safety: the caller passes a live, uniquely owned TileData3D box.
    Ok(unsafe { &mut *data.cast::<TileData3D>() })
}

/// Allocate an empty `TileData3D`: no cells and empty bounds at the
/// origin. Dispose with [`acacia_tilemap3d_tile_data_dispose`].
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_new() -> *mut c_void {
    into_handle(TileData3D::new())
}

/// Decode `TileData3D` asset bytes into a new handle, or return null with
/// the reason as the last error. Dispose with
/// [`acacia_tilemap3d_tile_data_dispose`].
///
/// # Safety
///
/// `bytes_ptr` must point to `bytes_len` readable bytes; it may be null
/// only when `bytes_len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_decode(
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
    match TileData3D::from_bytes(bytes) {
        Ok(data) => into_handle(data),
        Err(err) => {
            set_last_error(&err.to_string());
            std::ptr::null_mut()
        }
    }
}

/// Free a handle from [`acacia_tilemap3d_tile_data_new`] or
/// [`acacia_tilemap3d_tile_data_decode`]. A null handle is a no-op.
///
/// # Safety
///
/// `data` must be null or a live handle that is not used again.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_dispose(data: *mut c_void) {
    if data.is_null() {
        return;
    }
    // Safety: the caller hands back the uniquely owned box exactly once.
    drop(unsafe { Box::from_raw(data.cast::<TileData3D>()) });
}

/// Encode the tile data as `TileData3D` asset bytes. `out_len` always
/// receives the encoded length; the bytes are copied into `out_buf` only
/// when `buf_len` is large enough, so callers probe with `buf_len = 0` and
/// retry.
///
/// # Safety
///
/// `data` must be a live handle; `out_buf` must point to at least
/// `buf_len` writable bytes (it may be null only when `buf_len` is 0);
/// `out_len` must be a valid, writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_encode(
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

/// Read the cell bounds as the min cell and the size, six `i32`s.
///
/// # Safety
///
/// `data` must be a live handle; `out_bounds` must point to six writable
/// `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_cell_bounds(
    data: *const c_void,
    out_bounds: *mut i32,
) -> StatusCode {
    if out_bounds.is_null() {
        set_last_error("null bounds output pointer");
        return StatusCode::InvalidArgument;
    }
    match unsafe { tile_data(data) } {
        Ok(data) => {
            unsafe { write_bounds(out_bounds, data.cell_bounds()) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Read how many cells hold a tile.
///
/// # Safety
///
/// `data` must be a live handle; `out_count` must be a valid, writable
/// `i32` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_used_cell_count(
    data: *const c_void,
    out_count: *mut i32,
) -> StatusCode {
    if out_count.is_null() {
        set_last_error("null cell count output pointer");
        return StatusCode::InvalidArgument;
    }
    let data = match unsafe { tile_data(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let Ok(count) = i32::try_from(data.used_cell_count()) else {
        set_last_error("the used cell count does not fit an i32");
        return StatusCode::InvalidArgument;
    };
    unsafe { *out_count = count };
    StatusCode::Ok
}

/// Read the cells that hold a tile, chunk by chunk, as `x, y, z` triples.
/// `out_count` always receives the cell count; the cells are copied into
/// `out_cells` only when `capacity` cells fit them all.
///
/// # Safety
///
/// `data` must be a live handle; `out_cells` must point to `capacity * 3`
/// writable `i32`s (it may be null only when `capacity` is 0); `out_count`
/// must be a valid, writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_used_cells(
    data: *const c_void,
    out_cells: *mut i32,
    capacity: i32,
    out_count: *mut i32,
) -> StatusCode {
    if let Err(status) = check_cell_buffer(out_cells, capacity, out_count) {
        return status;
    }
    let data = match unsafe { tile_data(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let cells: Vec<IVec3> = data.used_cells().map(|(cell, _)| cell).collect();
    unsafe { write_cells(&cells, out_cells, capacity, out_count) }
}

/// Read the cell value at `(x, y, z)`: the tile id (`-1` = empty, which
/// every cell outside the bounds is) and the orientation index.
///
/// # Safety
///
/// `data` must be a live handle; `out_tile` and `out_orientation` must be
/// valid, writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_tile(
    data: *const c_void,
    x: i32,
    y: i32,
    z: i32,
    out_tile: *mut i32,
    out_orientation: *mut u8,
) -> StatusCode {
    if out_tile.is_null() || out_orientation.is_null() {
        set_last_error("null tile output pointer");
        return StatusCode::InvalidArgument;
    }
    match unsafe { tile_data(data) } {
        Ok(data) => {
            let tile = data.get_tile(IVec3::new(x, y, z));
            unsafe { write_tile(tile, out_tile, out_orientation) };
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Write the tile id at `(x, y, z)` turned to orientation index
/// `orientation` (`tile_id = -1` clears). A tile outside the bounds grows
/// them to hold the cell. The id is not checked against a tileset: the
/// data names none.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_set_tile(
    data: *mut c_void,
    x: i32,
    y: i32,
    z: i32,
    tile_id: i32,
    orientation: u8,
) -> StatusCode {
    let tile = match unchecked_cell(tile_id, orientation) {
        Ok(tile) => tile,
        Err(status) => return status,
    };
    match unsafe { tile_data_mut(data) } {
        Ok(data) => bounds_status(data.set_tile(IVec3::new(x, y, z), tile)),
        Err(status) => status,
    }
}

/// Write one tile id and orientation to every cell of the box at `(x, y,
/// z)` of size `(width, height, depth)`. A tile grows the bounds to hold
/// the box; `tile_id = -1` clears the box's cells inside the bounds.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_box_fill(
    data: *mut c_void,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
    tile_id: i32,
    orientation: u8,
) -> StatusCode {
    let area = match checked_bounds(IVec3::new(x, y, z), IVec3::new(width, height, depth)) {
        Ok(area) => area,
        Err(status) => return status,
    };
    let tile = match unchecked_cell(tile_id, orientation) {
        Ok(tile) => tile,
        Err(status) => return status,
    };
    match unsafe { tile_data_mut(data) } {
        Ok(data) => bounds_status(data.box_fill(area, tile)),
        Err(status) => status,
    }
}

/// Resize the cell bounds to the box at `(x, y, z)` of size `(width,
/// height, depth)`, keeping the tiles inside both the old and the new
/// bounds and dropping the rest.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_resize_bounds(
    data: *mut c_void,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
) -> StatusCode {
    let bounds = match checked_bounds(IVec3::new(x, y, z), IVec3::new(width, height, depth)) {
        Ok(bounds) => bounds,
        Err(status) => return status,
    };
    match unsafe { tile_data_mut(data) } {
        Ok(data) => {
            data.resize_bounds(bounds);
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty
/// bounds at the origin when none does, and free the chunks left empty.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_compress_bounds(
    data: *mut c_void,
) -> StatusCode {
    match unsafe { tile_data_mut(data) } {
        Ok(data) => {
            data.compress_bounds();
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Find the first occupied cell along the local ray from `origin` towards
/// `direction`, for cells of `cell_size`, no further than `max_distance`
/// local units. Outputs as `acacia_tilemap3d_raycast`; a zero direction or
/// a cell size that is not positive misses.
///
/// # Safety
///
/// `data` must be a live handle; the outputs as for
/// `acacia_tilemap3d_raycast`.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_raycast(
    data: *const c_void,
    origin: FfiVec3,
    direction: FfiVec3,
    cell_size: FfiVec3,
    max_distance: f32,
    out_cell: *mut i32,
    out_normal: *mut i32,
    out_distance: *mut f32,
    out_tile: *mut i32,
    out_orientation: *mut u8,
    out_found: *mut u8,
) -> StatusCode {
    let outputs = HitOutputs {
        cell: out_cell,
        normal: out_normal,
        distance: out_distance,
        tile: out_tile,
        orientation: out_orientation,
        found: out_found,
    };
    if let Err(status) = outputs.check() {
        return status;
    }
    let ray = finite(origin, "ray origin").and_then(|origin| {
        let direction = finite(direction, "ray direction")?;
        let cell_size = finite(cell_size, "cell size")?;
        if max_distance.is_nan() || max_distance < 0.0 {
            set_last_error(&format!("max distance {max_distance} is not zero or more"));
            return Err(StatusCode::InvalidArgument);
        }
        Ok((origin, direction, cell_size))
    });
    let (origin, direction, cell_size) = match ray {
        Ok(ray) => ray,
        Err(status) => return status,
    };
    match unsafe { tile_data(data) } {
        Ok(data) => {
            let hit = data.raycast(origin, direction, cell_size, max_distance);
            unsafe { outputs.write(hit) }
        }
        Err(status) => status,
    }
}
