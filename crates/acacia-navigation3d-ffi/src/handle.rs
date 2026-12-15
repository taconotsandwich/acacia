use crate::agent::{vec3_from_ffi, vec3_to_ffi};
use crate::registry;
use acacia_navigation_ffi::query::write_path_into_buffer;
use acacia_navigation_ffi::status::{ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, FFI_ERROR, FFI_TRUE, ffi_bool};
use acacia_navigation3d::TileCoord;
use acacia_navigation3d::tiled::format::read_tile;
use acacia_scripting_core::abi::{Out, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiVec3, report};

/// Decode an ATIL-encoded tile blob into a handle-owned [`NavMeshTile`].
/// Writes the decoded tile coordinate and polygon count into the non-null out
/// parameters and returns a non-zero handle, or `0` on error.
///
/// # Safety
///
/// Unless `len` is zero, `bytes` must point to `len` readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tile_from_bytes(
    bytes: *const u8,
    len: u32,
    out_x: Out<'_, i32>,
    out_z: Out<'_, i32>,
    out_polygon_count: Out<'_, u32>,
) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `bytes` as `len` readable bytes of the tile blob.
        let blob = match unsafe { slice(bytes, len) } {
            Ok(blob) => blob,
            Err(err) => {
                report("bytes", err);
                return 0;
            }
        };
        if blob.is_empty() {
            set_last_error("tile blob must not be empty");
            return 0;
        }
        let tile = match read_tile(blob) {
            Ok(tile) => tile,
            Err(err) => {
                set_last_error(&format!("failed to decode tile blob: {err}"));
                return 0;
            }
        };
        let coord = tile.coord();
        let polygon_count = tile.polygon_count() as u32;
        let handle = registry::insert_tile(tile);
        if handle == 0 {
            set_last_error("failed to register decoded navmesh tile");
            return 0;
        }
        out_x.write(coord.x);
        out_z.write(coord.z);
        out_polygon_count.write(polygon_count);
        handle
    })
}

/// Release a decoded [`NavMeshTile`] handle. No-op when the handle is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tile_destroy(handle: u64) {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return;
        }
        registry::remove_tile(handle);
    });
}

/// Allocate a new tiled navmesh and return its opaque handle. Returns 0 if
/// `tile_size` is not strictly positive.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_create(tile_size: f32, agent_type_id: u32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        if tile_size.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            set_last_error("tile_size must be > 0");
            return 0;
        }
        registry::insert_new_tiled(tile_size, agent_type_id)
    })
}

/// Release the tiled navmesh identified by `handle`. No-op when the handle
/// is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_destroy(handle: u64) {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return;
        }
        registry::remove_tiled(handle);
    })
}

/// Load a decoded [`NavMeshTile`] handle into the tiled navmesh `handle`.
/// When `use_coord_override` is non-zero, loads the tile at
/// `(override_x, override_z)` instead of its embedded coordinate.
/// Returns `1` on success, `255` on invalid handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_load_tile(
    handle: u64,
    tile_handle: u64,
    use_coord_override: u8,
    override_x: i32,
    override_z: i32,
) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            set_last_error("tiled navmesh handle must not be zero");
            return FFI_ERROR;
        }
        if tile_handle == 0 {
            set_last_error("navmesh tile handle must not be zero");
            return FFI_ERROR;
        }
        let coord_override = (use_coord_override != 0).then(|| TileCoord::new(override_x, override_z));
        match registry::load_tile(handle, tile_handle, coord_override) {
            Some(_) => FFI_TRUE,
            None => {
                set_last_error("tiled navmesh or tile handle not found");
                FFI_ERROR
            }
        }
    })
}

/// Unload the tile at `(x, z)` from the tiled navmesh. Returns 1 if the tile
/// was loaded and is now removed, 0 if it was not present, and 255 if the
/// handle is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_unload_tile(handle: u64, x: i32, z: i32) -> u8 {
    acacia_scripting_core::abi::guard(|| {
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
    })
}

/// Compute a cross-tile path. Mirrors the contract of the single-mesh
/// `acacia_nav3d_find_path`: returns the number of waypoints written,
/// [`TRUNCATED`] when the buffer is too small (`out_count` is still set to the
/// full waypoint count), or a negative status code on error.
///
/// # Safety
///
/// Unless `out_capacity` is zero, `out_waypoints` must point to
/// `out_capacity` writable `FfiVec3` elements. The other out parameters may
/// be null (skipped).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tiled_find_path(
    handle: u64,
    start: FfiVec3,
    goal: FfiVec3,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        if handle == 0 {
            return ERROR_INVALID_HANDLE;
        }
        let Some(query) = registry::query(handle) else {
            return ERROR_INVALID_HANDLE;
        };
        // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints.
        let out = match unsafe { out_slice(out_waypoints, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_waypoints", err);
                return ERROR_INVALID_ARG;
            }
        };
        let path = query.find_path(vec3_from_ffi(start), vec3_from_ffi(goal));
        write_path_into_buffer(
            &path,
            out,
            out_capacity,
            out_count,
            out_is_complete,
            out_total_length,
            vec3_to_ffi,
        )
    })
}
