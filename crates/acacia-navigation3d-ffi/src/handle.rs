use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use std::sync::Arc;

use crate::agent::{vec3_from_ffi, vec3_to_ffi};
use crate::registry;
use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice, query_out_slice, slice};
use acacia_navigation::area_costs::NavAreaCosts;
use acacia_navigation_ffi::query::write_path_into_buffer;
use acacia_navigation_ffi::status::{
    ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, FFI_ERROR, FFI_FALSE, FFI_TRUE, ffi_bool,
};
use acacia_navigation3d::tiled::format::read_tile;
use acacia_navigation3d::{TileCoord, TiledNavMeshQuery};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_resource_optional;
use acacia_scripting_core::{FfiVec3, StatusCode, report};

/// FFI-safe mirror of [`acacia_navigation3d::TileCoord`].
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfiTileCoord {
    pub x: i32,
    pub z: i32,
}

impl From<TileCoord> for FfiTileCoord {
    fn from(coord: TileCoord) -> Self {
        Self { x: coord.x, z: coord.z }
    }
}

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
    acacia_ffi_abi::guard(|| {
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
        let handle = registry::insert_tile(Arc::new(tile));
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
    acacia_ffi_abi::guard(|| {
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
    acacia_ffi_abi::guard(|| {
        let agent_type_id = NavAgentTypeId::new(agent_type_id);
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
    acacia_ffi_abi::guard(|| {
        if handle == 0 {
            return;
        }
        registry::remove_tiled(handle);
    })
}

/// Read the uniform tile size of `handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_get_tile_size(handle: u64, out_size: Out<'_, f32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_size.is_null() {
            report("out_size", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        out_size.write(tiled.tile_size());
        FFI_TRUE
    })
}

/// Read the agent type id of `handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_get_agent_type_id(handle: u64, out_id: Out<'_, u32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_id.is_null() {
            report("out_id", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        out_id.write(tiled.agent_type_id().value());
        FFI_TRUE
    })
}

/// Read the monotonic mutation generation of `handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_get_generation(handle: u64, out_generation: Out<'_, u64>) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_generation.is_null() {
            report("out_generation", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        out_generation.write(tiled.generation());
        FFI_TRUE
    })
}

/// Read the number of currently loaded tiles in `handle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_loaded_tile_count(handle: u64, out_count: Out<'_, u32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_count.is_null() {
            report("out_count", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        let Ok(count) = u32::try_from(tiled.loaded_tile_count()) else {
            set_last_error("loaded tile count exceeds u32");
            return FFI_ERROR;
        };
        out_count.write(count);
        FFI_TRUE
    })
}

/// Copy all loaded tile coordinates into `out_coords` and write the total count
/// into `out_required`. A null `out_coords` queries only the count.
///
/// # Safety
///
/// `out_coords` points to `out_capacity` writable `FfiTileCoord` slots, or is
/// null to ask only for the count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tiled_loaded_tiles(
    handle: u64,
    out_coords: *mut FfiTileCoord,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_required.is_null() {
            return report("out_required", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_coords` as `out_capacity` writable slots, or null.
        let out_coords = match unsafe { query_out_slice(out_coords, out_capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_coords", err),
        };
        let mut out_required = out_required;
        out_required.reborrow().write(0);
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return StatusCode::InvalidHandle;
        };
        let coords: Vec<FfiTileCoord> = tiled.loaded_tiles().into_iter().map(FfiTileCoord::from).collect();
        let Ok(total) = u32::try_from(copy_truncating(out_coords, &coords).required) else {
            set_last_error("loaded tile count exceeds u32");
            return StatusCode::InternalError;
        };
        out_required.write(total);
        StatusCode::Ok
    })
}

/// Whether `(x, z)` is currently loaded in `handle`.
/// Returns `1` if loaded, `0` if not loaded, `255` on invalid handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_is_loaded(handle: u64, x: i32, z: i32) -> u8 {
    acacia_ffi_abi::guard(|| {
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        ffi_bool(tiled.is_loaded(TileCoord::new(x, z)))
    })
}

/// Fetch a handle to the loaded tile at `(x, z)`. Writes `0` to
/// `out_tile_handle` when no tile is loaded at that coordinate, or a non-zero
/// `NavMeshTile` handle and its polygon count when present.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_get_tile(
    handle: u64,
    x: i32,
    z: i32,
    out_tile_handle: Out<'_, u64>,
    out_polygon_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_tile_handle.is_null() {
            return report("out_tile_handle", ArgError::Null { len: None });
        }
        let mut out_tile_handle = out_tile_handle;
        out_tile_handle.reborrow().write(0);
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return StatusCode::InvalidHandle;
        };
        let Some(tile) = tiled.tile(TileCoord::new(x, z)) else {
            return StatusCode::Ok;
        };
        let polygon_count = tile.polygon_count() as u32;
        let tile_handle = registry::insert_tile(tile);
        if tile_handle == 0 {
            set_last_error("failed to register navmesh tile handle");
            return StatusCode::InternalError;
        }
        out_tile_handle.write(tile_handle);
        out_polygon_count.write(polygon_count);
        StatusCode::Ok
    })
}

/// Copy coordinates of all loaded tiles overlapping `[min, max]` into
/// `out_coords` and write the total count to `out_required`.
///
/// # Safety
///
/// `out_coords` points to `out_capacity` writable `FfiTileCoord` slots, or is
/// null to ask only for the count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tiled_query_tiles_in_aabb(
    handle: u64,
    min: FfiVec3,
    max: FfiVec3,
    out_coords: *mut FfiTileCoord,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_required.is_null() {
            return report("out_required", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_coords` as `out_capacity` writable slots, or null.
        let out_coords = match unsafe { query_out_slice(out_coords, out_capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_coords", err),
        };
        let mut out_required = out_required;
        out_required.reborrow().write(0);
        let min = vec3_from_ffi(min);
        let max = vec3_from_ffi(max);
        if !(min.is_finite() && max.is_finite()) {
            set_last_error("query_tiles_in_aabb bounds must be finite");
            return StatusCode::InvalidArgument;
        }
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return StatusCode::InvalidHandle;
        };
        let coords: Vec<FfiTileCoord> = tiled
            .query_tiles_in_aabb(min, max)
            .into_iter()
            .map(FfiTileCoord::from)
            .collect();
        let Ok(total) = u32::try_from(copy_truncating(out_coords, &coords).required) else {
            set_last_error("queried tile count exceeds u32");
            return StatusCode::InternalError;
        };
        out_required.write(total);
        StatusCode::Ok
    })
}

/// Read the world-space bounds of all loaded tiles in `handle`.
/// Returns `1` and writes `out_min` / `out_max` when at least one tile is
/// loaded, `0` when empty, or `255` on invalid handle or null out pointers.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_get_bounds(
    handle: u64,
    out_min: Out<'_, FfiVec3>,
    out_max: Out<'_, FfiVec3>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_min.is_null() {
            report("out_min", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        if out_max.is_null() {
            report("out_max", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        let Some(bounds) = tiled.bounds() else {
            return FFI_FALSE;
        };
        out_min.write(vec3_to_ffi(bounds.min()));
        out_max.write(vec3_to_ffi(bounds.max()));
        FFI_TRUE
    })
}

/// Whether `handle` has both a streaming source and streaming policy configured.
/// Returns `1` if configured, `0` if not, `255` on invalid handle.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_has_streaming_config(handle: u64) -> u8 {
    acacia_ffi_abi::guard(|| {
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return FFI_ERROR;
        };
        ffi_bool(tiled.has_streaming_config())
    })
}

/// Copy coordinates of all tiles currently pending streaming loads into
/// `out_coords` and write the total count into `out_required`. A null
/// `out_coords` queries only the count.
///
/// # Safety
///
/// `out_coords` points to `out_capacity` writable `FfiTileCoord` slots, or is
/// null to ask only for the count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tiled_pending_streaming_tiles(
    handle: u64,
    out_coords: *mut FfiTileCoord,
    out_capacity: u32,
    out_required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_required.is_null() {
            return report("out_required", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_coords` as `out_capacity` writable slots, or null.
        let out_coords = match unsafe { query_out_slice(out_coords, out_capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_coords", err),
        };
        let mut out_required = out_required;
        out_required.reborrow().write(0);
        let Some(tiled) = registry::tiled(handle) else {
            set_last_error("tiled navmesh handle not found");
            return StatusCode::InvalidHandle;
        };
        let coords: Vec<FfiTileCoord> = tiled
            .pending_streaming_tiles()
            .into_iter()
            .map(FfiTileCoord::from)
            .collect();
        let Ok(total) = u32::try_from(copy_truncating(out_coords, &coords).required) else {
            set_last_error("pending streaming tile count exceeds u32");
            return StatusCode::InternalError;
        };
        out_required.write(total);
        StatusCode::Ok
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
    acacia_ffi_abi::guard(|| {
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
    acacia_ffi_abi::guard(|| {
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

/// Allocate a new [`TiledNavMeshQuery`] over `tiled_handle` that starts with the
/// area costs the world has for its agent type. Returns `0` when `tiled_handle`
/// is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_query_create(tiled_handle: u64) -> u64 {
    acacia_ffi_abi::guard(|| {
        if tiled_handle == 0 {
            set_last_error("tiled navmesh handle must not be zero");
            return 0;
        }
        let costs = read_resource_optional::<NavAreaCosts, _>(NavAreaCosts::clone)
            .flatten()
            .unwrap_or_default();
        let handle = registry::insert_new_query(tiled_handle, &costs);
        if handle == 0 {
            set_last_error("tiled navmesh handle not found");
        }
        handle
    })
}

/// Release a [`TiledNavMeshQuery`] handle. No-op when the handle is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_query_destroy(query_handle: u64) {
    acacia_ffi_abi::guard(|| {
        if query_handle == 0 {
            return;
        }
        registry::remove_query(query_handle);
    });
}

/// Set the per-query traversal cost for `area`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_query_set_area_cost(query_handle: u64, area: u8, cost: f32) -> u8 {
    acacia_ffi_abi::guard(|| {
        let set = |query: &mut TiledNavMeshQuery| query.set_area_cost(NavAreaId::new(area)?, cost);
        match registry::with_query_mut(query_handle, set) {
            Some(Ok(())) => FFI_TRUE,
            Some(Err(error)) => {
                set_last_error(&error.to_string());
                FFI_ERROR
            }
            None => {
                set_last_error("tiled navmesh query handle not found");
                FFI_ERROR
            }
        }
    })
}

/// Read the per-query traversal cost for `area`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_query_get_area_cost(query_handle: u64, area: u8, out_cost: Out<'_, f32>) -> u8 {
    acacia_ffi_abi::guard(|| {
        if out_cost.is_null() {
            report("out_cost", ArgError::Null { len: None });
            return FFI_ERROR;
        }
        let area = match NavAreaId::new(area) {
            Ok(area) => area,
            Err(error) => {
                set_last_error(&error.to_string());
                return FFI_ERROR;
            }
        };
        let Some(cost) = registry::with_query_mut(query_handle, |query| query.area_cost(area)) else {
            set_last_error("tiled navmesh query handle not found");
            return FFI_ERROR;
        };
        out_cost.write(cost);
        FFI_TRUE
    })
}

/// Find the nearest polygon across loaded tiles to `pos` within `extents`.
/// Returns `1` and fills the out parameters, each of which may be null, with the
/// polygon, its nearest point and the distance to it, `0` when none is in range, `255` on invalid
/// handle or arguments.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav3d_tiled_query_find_nearest_poly(
    query_handle: u64,
    pos: FfiVec3,
    extents: FfiVec3,
    out_tile: Out<'_, FfiTileCoord>,
    out_poly: Out<'_, u32>,
    out_position: Out<'_, FfiVec3>,
    out_distance: Out<'_, f32>,
) -> u8 {
    acacia_ffi_abi::guard(|| {
        let pos = vec3_from_ffi(pos);
        let extents = vec3_from_ffi(extents);
        if !(pos.is_finite() && extents.is_finite()) {
            set_last_error("find_nearest_poly requires finite pos and extents");
            return FFI_ERROR;
        }
        let Some(found) = registry::with_query_mut(query_handle, |query| query.find_nearest_poly(pos, extents)) else {
            set_last_error("tiled navmesh query handle not found");
            return FFI_ERROR;
        };
        let Some(hit) = found else {
            return FFI_FALSE;
        };
        out_tile.write(FfiTileCoord::from(hit.poly.tile));
        out_poly.write(hit.poly.poly);
        out_position.write(vec3_to_ffi(hit.position));
        out_distance.write(hit.distance);
        FFI_TRUE
    })
}

/// Compute a cross-tile path on `query_handle`. Mirrors the contract of the
/// single-mesh `acacia_nav3d_find_path`: returns the number of waypoints
/// written, [`TRUNCATED`] when the buffer is too small (`out_count` is still
/// set to the full waypoint count), or a negative status code on error.
///
/// # Safety
///
/// Unless `out_capacity` is zero, `out_waypoints` must point to
/// `out_capacity` writable `FfiVec3` elements. The other out parameters may
/// be null (skipped).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav3d_tiled_query_find_path(
    query_handle: u64,
    start: FfiVec3,
    goal: FfiVec3,
    out_waypoints: *mut FfiVec3,
    out_capacity: u32,
    out_count: Out<'_, u32>,
    out_is_complete: Out<'_, u8>,
    out_total_length: Out<'_, f32>,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        if query_handle == 0 {
            return ERROR_INVALID_HANDLE;
        }
        // SAFETY: C# passes `out_waypoints` as `out_capacity` writable waypoints.
        let out = match unsafe { out_slice(out_waypoints, out_capacity) } {
            Ok(out) => out,
            Err(err) => {
                report("out_waypoints", err);
                return ERROR_INVALID_ARG;
            }
        };
        let Some(path) = registry::with_query_mut(query_handle, |query| {
            query.find_path(vec3_from_ffi(start), vec3_from_ffi(goal))
        }) else {
            return ERROR_INVALID_HANDLE;
        };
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
