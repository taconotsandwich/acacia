//! FFI exports for the managed `TileData3D` codec: a script-owned sparse
//! grid decoded from and encoded to `TileData3D` asset bytes, edited with
//! the same cell and bounds rules as `Tilemap3D`. Handles are generational
//! `u64` ids; every call but `new`, `decode` and `dispose` fails with
//! `InvalidArgument` on id `0` and `InvalidHandle` on an id that is not
//! live.

use acacia_scripting_core::abi::SyncHandleTable;
use acacia_scripting_core::abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::binary_codec::{decode_handle, encode_handle};
use acacia_scripting_core::{FfiVec3, StatusCode, report};
use acacia_tilemap::tilemap3d::TileData3D;
use glam::IVec3;

use crate::common::{
    HitOutputs, bounds_out, bounds_status, checked_bounds, finite, unchecked_cell, write_cells, write_tile,
};

static TILE_DATA: SyncHandleTable<TileData3D> = SyncHandleTable::new();

/// Allocate an empty `TileData3D`: no cells and empty bounds at the
/// origin. Returns its handle, or `0` with the reason as the last error.
/// Dispose with [`acacia_tilemap3d_tile_data_dispose`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_new() -> u64 {
    acacia_scripting_core::abi::guard(|| {
        TILE_DATA.insert_or_error(TileData3D::new(), "every tile data handle is in use")
    })
}

/// Decode `TileData3D` asset bytes into a new handle, or return `0` with
/// the reason as the last error. Dispose with
/// [`acacia_tilemap3d_tile_data_dispose`].
///
/// # Safety
///
/// `bytes_ptr` must point to `bytes_len` readable bytes; it may be null
/// only when `bytes_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_decode(bytes_ptr: *const u8, bytes_len: i32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `bytes_ptr` as `bytes_len` readable bytes, or null
        // with a zero length.
        unsafe {
            decode_handle(
                &TILE_DATA,
                "every tile data handle is in use",
                bytes_ptr,
                bytes_len,
                TileData3D::from_bytes,
            )
        }
    })
}

/// Free a handle from [`acacia_tilemap3d_tile_data_new`] or
/// [`acacia_tilemap3d_tile_data_decode`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_dispose(data: u64) {
    acacia_scripting_core::abi::guard(|| {
        let _ = TILE_DATA.remove(data);
    })
}

/// Encode the tile data as `TileData3D` asset bytes. `out_len` always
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
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_encode(
    data: u64,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null with a
        // zero length.
        unsafe {
            encode_handle(&TILE_DATA, data, "tile data", out_buf, buf_len, out_len, |d| {
                d.to_bytes()
            })
        }
    })
}

/// Read the cell bounds as the min cell and the size, six `i32`s.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_get_cell_bounds(data: u64, out_bounds: Out<'_, [i32; 6]>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_bounds.is_null() {
            return report("out_bounds", ArgError::Null { len: None });
        }
        match TILE_DATA.with_checked(data, "tile data", |data| data.cell_bounds()) {
            Ok(bounds) => {
                out_bounds.write(bounds_out(bounds));
                StatusCode::Ok
            }
            Err(err) => err.into(),
        }
    })
}

/// Read how many cells hold a tile.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_get_used_cell_count(data: u64, out_count: Out<'_, i32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        let used = match TILE_DATA.with_checked(data, "tile data", |data| data.used_cell_count()) {
            Ok(used) => used,
            Err(err) => return err.into(),
        };
        let Ok(count) = i32::try_from(used) else {
            set_last_error("the used cell count does not fit an i32");
            return StatusCode::InvalidArgument;
        };
        out_count.write(count);
        StatusCode::Ok
    })
}

/// Read the cells that hold a tile, chunk by chunk, as `x, y, z` triples.
/// `out_count` always receives the cell count; the cells are copied into
/// `out_cells` only when `capacity` cells fit them all.
///
/// # Safety
///
/// `out_cells` must point to `capacity * 3` writable `i32`s (it may be null
/// only when `capacity` is 0).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_data_get_used_cells(
    data: u64,
    out_cells: *mut i32,
    capacity: i32,
    out_count: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_count.is_null() {
            return report("out_count", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_cells` as `capacity` writable `x, y, z` triples
        // of `i32`, or null with a zero capacity.
        let out_cells = match unsafe { out_slice(out_cells.cast::<[i32; 3]>(), capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_cells", err),
        };
        let written = TILE_DATA.with_checked(data, "tile data", |data| {
            write_cells(data.used_cells().map(|(cell, _)| cell), out_cells, out_count)
        });
        written.unwrap_or_else(StatusCode::from)
    })
}

/// Read the cell value at `(x, y, z)`: the tile id (`-1` = empty, which
/// every cell outside the bounds is) and the orientation index.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_get_tile(
    data: u64,
    x: i32,
    y: i32,
    z: i32,
    out_tile: Out<'_, i32>,
    out_orientation: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_tile.is_null() {
            return report("out_tile", ArgError::Null { len: None });
        }
        if out_orientation.is_null() {
            return report("out_orientation", ArgError::Null { len: None });
        }
        match TILE_DATA.with_checked(data, "tile data", |data| data.get_tile(IVec3::new(x, y, z))) {
            Ok(tile) => {
                write_tile(tile, out_tile, out_orientation);
                StatusCode::Ok
            }
            Err(err) => err.into(),
        }
    })
}

/// Write the tile id at `(x, y, z)` turned to orientation index
/// `orientation` (`tile_id = -1` clears). A tile outside the bounds grows
/// them to hold the cell. The id is not checked against a tileset: the
/// data names none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_set_tile(
    data: u64,
    x: i32,
    y: i32,
    z: i32,
    tile_id: i32,
    orientation: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let tile = match unchecked_cell(tile_id, orientation) {
            Ok(tile) => tile,
            Err(status) => return status,
        };
        TILE_DATA
            .with_mut_checked(data, "tile data", |data| {
                bounds_status(data.set_tile(IVec3::new(x, y, z), tile))
            })
            .unwrap_or_else(StatusCode::from)
    })
}

/// Write one tile id and orientation to every cell of the box at `(x, y,
/// z)` of size `(width, height, depth)`. A tile grows the bounds to hold
/// the box; `tile_id = -1` clears the box's cells inside the bounds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_tilemap3d_tile_data_box_fill(
    data: u64,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
    tile_id: i32,
    orientation: u8,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let area = match checked_bounds(IVec3::new(x, y, z), IVec3::new(width, height, depth)) {
            Ok(area) => area,
            Err(status) => return status,
        };
        let tile = match unchecked_cell(tile_id, orientation) {
            Ok(tile) => tile,
            Err(status) => return status,
        };
        TILE_DATA
            .with_mut_checked(data, "tile data", |data| bounds_status(data.box_fill(area, tile)))
            .unwrap_or_else(StatusCode::from)
    })
}

/// Resize the cell bounds to the box at `(x, y, z)` of size `(width,
/// height, depth)`, keeping the tiles inside both the old and the new
/// bounds and dropping the rest.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_resize_bounds(
    data: u64,
    x: i32,
    y: i32,
    z: i32,
    width: i32,
    height: i32,
    depth: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let bounds = match checked_bounds(IVec3::new(x, y, z), IVec3::new(width, height, depth)) {
            Ok(bounds) => bounds,
            Err(status) => return status,
        };
        match TILE_DATA.with_mut_checked(data, "tile data", |data| data.resize_bounds(bounds)) {
            Ok(_) => StatusCode::Ok,
            Err(err) => err.into(),
        }
    })
}

/// Shrink the cell bounds to the cells that hold a tile, or to empty
/// bounds at the origin when none does, and free the chunks left empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_data_compress_bounds(data: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        match TILE_DATA.with_mut_checked(data, "tile data", TileData3D::compress_bounds) {
            Ok(_) => StatusCode::Ok,
            Err(err) => err.into(),
        }
    })
}

/// Find the first occupied cell along the local ray from `origin` towards
/// `direction`, for cells of `cell_size`, no further than `max_distance`
/// local units. Outputs as `acacia_tilemap3d_raycast`; a zero direction or
/// a cell size that is not positive misses.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn acacia_tilemap3d_tile_data_raycast(
    data: u64,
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
    acacia_scripting_core::abi::guard(|| {
        let outputs = match HitOutputs::new(out_cell, out_normal, out_distance, out_tile, out_orientation, out_found) {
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
        match TILE_DATA.with_checked(data, "tile data", |data| {
            data.raycast(origin, direction, cell_size, max_distance)
        }) {
            Ok(hit) => outputs.write(hit),
            Err(err) => err.into(),
        }
    })
}
