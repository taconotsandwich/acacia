use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::FfiVec3;
use glam::Vec3;

use super::{ffi_bool, registry, ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, FFI_ERROR, TRUNCATED};

fn vec3_from_ffi(v: FfiVec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

/// Allocate a new tiled navmesh and return its opaque handle. Returns 0 if
/// `tile_size` is not strictly positive.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tiled_nav_create(tile_size: f32, agent_type_id: u32) -> u64 {
    if tile_size.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        set_last_error("tile_size must be > 0");
        return 0;
    }
    registry::insert_new_tiled(tile_size, agent_type_id)
}

/// Release the tiled navmesh identified by `handle`. No-op when the handle
/// is invalid.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tiled_nav_destroy(handle: u64) {
    if handle == 0 {
        return;
    }
    registry::remove_tiled(handle);
}

/// Load an ATIL-encoded tile blob into the tiled navmesh `handle`. The tile
/// coordinate is taken from the blob. Returns the tile's x coord on success
/// or a negative status code on error (the z coord is recovered by the
/// caller via a separate API if needed; v1 keeps the surface minimal).
///
/// # Safety
///
/// `bytes` must point to `len` readable bytes (or null when `len == 0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tiled_nav_load_tile_from_bytes(
    handle: u64,
    bytes: *const u8,
    len: u32,
) -> i32 {
    if handle == 0 || bytes.is_null() || len == 0 {
        return ERROR_INVALID_ARG;
    }
    let slice = unsafe { std::slice::from_raw_parts(bytes, len as usize) };
    match registry::load_tile_from_bytes(handle, slice) {
        Some(Ok(coord)) => coord.x,
        Some(Err(_)) => {
            set_last_error("failed to decode tile blob");
            ERROR_INVALID_ARG
        }
        None => ERROR_INVALID_HANDLE,
    }
}

/// Unload the tile at `(x, z)` from the tiled navmesh. Returns 1 if the tile
/// was loaded and is now removed, 0 if it was not present, and 255 if the
/// handle is invalid.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tiled_nav_unload_tile(handle: u64, x: i32, z: i32) -> u8 {
    if handle == 0 {
        set_last_error("tiled navmesh handle must not be zero");
        return FFI_ERROR;
    }
    match registry::unload_tile(handle, x, z) {
        Some(removed) => ffi_bool(removed),
        None => {
            set_last_error("tiled navmesh handle not found");
            FFI_ERROR
        }
    }
}

/// Compute a cross-tile path. Mirrors the contract of the single-mesh
/// `acacia_nav_find_path`: returns the number of
/// waypoints written, [`TRUNCATED`] when the buffer is too small (the slot
/// out_count is still set to the full waypoint count), or a negative status
/// code on error.
///
/// # Safety
///
/// `out_waypoints` may be null when `out_capacity == 0`; otherwise must be
/// valid for `out_capacity` `FfiVec3` elements. Other out-pointers may be
/// null (skipped).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tiled_nav_find_path(
    handle: u64,
    start: FfiVec3,
    goal: FfiVec3,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: *mut u32,
    out_is_complete: *mut u8,
    out_total_length: *mut f32,
) -> i32 {
    if handle == 0 {
        return ERROR_INVALID_HANDLE;
    }
    let Some(query) = registry::query(handle) else {
        return ERROR_INVALID_HANDLE;
    };
    let path = query.find_path(vec3_from_ffi(start), vec3_from_ffi(goal));
    let waypoints = path.waypoints();
    let total = waypoints.len() as u32;
    let writeable = total.min(out_capacity);
    if !out_waypoints.is_null() && writeable > 0 {
        for (i, w) in waypoints.iter().take(writeable as usize).enumerate() {
            unsafe {
                *out_waypoints.add(i) = FfiVec3 {
                    x: w.x,
                    y: w.y,
                    z: w.z,
                };
            }
        }
    }
    if !out_count.is_null() {
        unsafe { *out_count = total };
    }
    if !out_is_complete.is_null() {
        unsafe { *out_is_complete = path.is_complete() as u8 };
    }
    if !out_total_length.is_null() {
        unsafe { *out_total_length = path.total_length() };
    }
    if total > out_capacity {
        TRUNCATED
    } else {
        writeable as i32
    }
}
