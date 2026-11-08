//! FFI exports for the managed `TileData3D` codec: a script-owned sparse
//! grid decoded from and encoded to `TileData3D` asset bytes, edited with
//! the same cell and bounds rules as `Tilemap3D`. Handles are opaque
//! `TileData3D` boxes; every call but `new`, `decode` and `dispose` fails
//! with `InvalidArgument` on a null handle.

use std::ffi::c_void;

use acacia_scripting_core::abi::{Out, copy_exact, out_slice, required, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode, report};
use glam::IVec3;

use crate::tilemap3d::TileData3D;

use super::common::{
    HitOutputs, bounds_out, bounds_status, checked_bounds, finite, unchecked_cell, write_cells,
    write_tile,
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
    // SAFETY: `data` is non-null, so the caller's contract makes it a live
    // `TileData3D` box from `into_handle` that nothing mutates for `'a`.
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
    // SAFETY: `data` is non-null, so the caller's contract makes it a live
    // `TileData3D` box from `into_handle` that nothing else reaches for `'a`.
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
    // SAFETY: C# passes `bytes_ptr` as `bytes_len` readable bytes, or null
    // with a zero length.
    let bytes = match unsafe { slice(bytes_ptr, bytes_len) } {
        Ok(bytes) => bytes,
        Err(err) => {
            report("bytes_ptr", err);
            return std::ptr::null_mut();
        }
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
    // SAFETY: `data` is non-null, so the caller hands back a `TileData3D`
    // box from `into_handle` exactly once and never uses it again.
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
/// `buf_len` writable bytes (it may be null only when `buf_len` is 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_encode(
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

/// Read the cell bounds as the min cell and the size, six `i32`s.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_cell_bounds(
    data: *const c_void,
    out_bounds: Out<'_, [i32; 6]>,
) -> StatusCode {
    let out_bounds = match required(out_bounds) {
        Ok(out) => out,
        Err(err) => return report("out_bounds", err),
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    match unsafe { tile_data(data) } {
        Ok(data) => {
            out_bounds.write(bounds_out(data.cell_bounds()));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Read how many cells hold a tile.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_used_cell_count(
    data: *const c_void,
    out_count: Out<'_, i32>,
) -> StatusCode {
    let out_count = match required(out_count) {
        Ok(out) => out,
        Err(err) => return report("out_count", err),
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    let data = match unsafe { tile_data(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    let Ok(count) = i32::try_from(data.used_cell_count()) else {
        set_last_error("the used cell count does not fit an i32");
        return StatusCode::InvalidArgument;
    };
    out_count.write(count);
    StatusCode::Ok
}

/// Read the cells that hold a tile, chunk by chunk, as `x, y, z` triples.
/// `out_count` always receives the cell count; the cells are copied into
/// `out_cells` only when `capacity` cells fit them all.
///
/// # Safety
///
/// `data` must be a live handle; `out_cells` must point to `capacity * 3`
/// writable `i32`s (it may be null only when `capacity` is 0).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_used_cells(
    data: *const c_void,
    out_cells: *mut i32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    let out_count = match required(out_count) {
        Ok(out) => out,
        Err(err) => return report("out_count", err),
    };
    // SAFETY: C# passes `out_cells` as `capacity` writable `x, y, z` triples
    // of `i32`, or null with a zero capacity.
    let out_cells = match unsafe { out_slice(out_cells.cast::<[i32; 3]>(), capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_cells", err),
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    let data = match unsafe { tile_data(data) } {
        Ok(data) => data,
        Err(status) => return status,
    };
    write_cells(
        data.used_cells().map(|(cell, _)| cell),
        out_cells,
        out_count,
    )
}

/// Read the cell value at `(x, y, z)`: the tile id (`-1` = empty, which
/// every cell outside the bounds is) and the orientation index.
///
/// # Safety
///
/// `data` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_tile(
    data: *const c_void,
    x: i32,
    y: i32,
    z: i32,
    out_tile: Out<'_, i32>,
    out_orientation: Out<'_, u8>,
) -> StatusCode {
    let out_tile = match required(out_tile) {
        Ok(out) => out,
        Err(err) => return report("out_tile", err),
    };
    let out_orientation = match required(out_orientation) {
        Ok(out) => out,
        Err(err) => return report("out_orientation", err),
    };
    // SAFETY: C# passes `data` as a live handle, or null.
    match unsafe { tile_data(data) } {
        Ok(data) => {
            write_tile(
                data.get_tile(IVec3::new(x, y, z)),
                out_tile,
                out_orientation,
            );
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
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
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
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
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
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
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
    // SAFETY: C# passes `data` as a live handle that nothing else touches for
    // the call, or null.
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
/// `data` must be a live handle.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_raycast(
    data: *const c_void,
    origin: FfiVec3,
    direction: FfiVec3,
    cell_size: FfiVec3,
    max_distance: f32,
    out_cell: Out<'_, [i32; 3]>,
    out_normal: Out<'_, [i32; 3]>,
    out_distance: Out<'_, f32>,
    out_tile: Out<'_, i32>,
    out_orientation: Out<'_, u8>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    let outputs = match HitOutputs::new(
        out_cell,
        out_normal,
        out_distance,
        out_tile,
        out_orientation,
        out_found,
    ) {
        Ok(outputs) => outputs,
        Err(status) => return status,
    };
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
    // SAFETY: C# passes `data` as a live handle, or null.
    match unsafe { tile_data(data) } {
        Ok(data) => outputs.write(data.raycast(origin, direction, cell_size, max_distance)),
        Err(status) => status,
    }
}
