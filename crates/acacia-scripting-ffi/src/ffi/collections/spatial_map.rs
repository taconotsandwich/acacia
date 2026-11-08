use std::ffi::c_void;

use acacia_collections::{SpatialHandle, SpatialMap, SpatialMapConfig};
use acacia_scripting_core::abi::{Out, out_slice, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiAabb3D, FfiSpatialHandle, report};
use glam::Vec3;

use super::{aabb_from_ffi, fill, validate_aabb, validate_non_negative_radius, vec3_is_finite};

fn spatial_handle_from_ffi(h: FfiSpatialHandle) -> SpatialHandle {
    SpatialHandle::from_raw_parts(h.index, h.generation)
}

fn spatial_handle_to_ffi(h: SpatialHandle) -> FfiSpatialHandle {
    let (index, generation) = h.into_raw_parts();
    FfiSpatialHandle { index, generation }
}

/// Allocate a new `SpatialMap<u64>` with the given root bounds and
/// subdivision configuration. Returns an opaque handle; dispose with
/// [`acacia_collections_spatial_map_dispose`].
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_new(
    bounds: FfiAabb3D,
    max_leaf_elements: u32,
    max_depth: u32,
) -> *mut c_void {
    if !validate_aabb(bounds) {
        return std::ptr::null_mut();
    }
    if max_leaf_elements == 0 {
        set_last_error("max leaf elements must be positive");
        return std::ptr::null_mut();
    }
    let config = SpatialMapConfig {
        bounds: aabb_from_ffi(bounds),
        max_leaf_elements,
        max_depth,
    };
    let map: Box<SpatialMap<u64>> = Box::new(SpatialMap::new(config));
    Box::into_raw(map).cast::<c_void>()
}

/// Free a `SpatialMap<u64>` previously returned by
/// [`acacia_collections_spatial_map_new`]. Safe to call with a null pointer
/// (no-op).
///
/// # Safety
///
/// `map` must either be null or have been returned by a prior call to
/// [`acacia_collections_spatial_map_new`] and not yet disposed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_dispose(map: *mut c_void) {
    if map.is_null() {
        return;
    }
    // SAFETY: contract above ensures `map` is a unique owned pointer.
    drop(unsafe { Box::from_raw(map.cast::<SpatialMap<u64>>()) });
}

/// Insert `value` with bounding box `aabb` into the map. Writes the resulting
/// stable handle to `out_handle`. Returns `true` on success, `false` when
/// `map` or `out_handle` is null.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_insert(
    map: *mut c_void,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: Out<'_, FfiSpatialHandle>,
) -> bool {
    if map.is_null() {
        return false;
    }
    let out_handle = match required(out_handle) {
        Ok(out) => out,
        Err(err) => {
            report("out_handle", err);
            return false;
        }
    };
    if !validate_aabb(aabb) {
        return false;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &mut *map.cast::<SpatialMap<u64>>() };
    let handle = map.insert(aabb_from_ffi(aabb), value);
    out_handle.write(spatial_handle_to_ffi(handle));
    true
}

/// Remove the element identified by `handle`. Returns `true` if an element was
/// removed; writes the removed value to `out_value` when true. Returns `false`
/// for stale handles or null `map`/`out_value`.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_remove(
    map: *mut c_void,
    handle: FfiSpatialHandle,
    out_value: Out<'_, u64>,
) -> bool {
    if map.is_null() {
        return false;
    }
    let out_value = match required(out_value) {
        Ok(out) => out,
        Err(err) => {
            report("out_value", err);
            return false;
        }
    };
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &mut *map.cast::<SpatialMap<u64>>() };
    match map.remove(spatial_handle_from_ffi(handle)) {
        Some(value) => {
            out_value.write(value);
            true
        }
        None => false,
    }
}

/// Update the AABB of an existing element. No-op for stale handles or null
/// pointer.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_update(
    map: *mut c_void,
    handle: FfiSpatialHandle,
    new_aabb: FfiAabb3D,
) {
    if map.is_null() {
        return;
    }
    if !validate_aabb(new_aabb) {
        return;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &mut *map.cast::<SpatialMap<u64>>() };
    map.update(spatial_handle_from_ffi(handle), aabb_from_ffi(new_aabb));
}

/// Remove all elements from the map. No-op when `map` is null.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_clear(map: *mut c_void) {
    if map.is_null() {
        return;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &mut *map.cast::<SpatialMap<u64>>() };
    map.clear();
}

/// Rebuild the map from its current live element set. Invalidates all
/// outstanding handles. No-op when `map` is null.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_rebuild(map: *mut c_void) {
    if map.is_null() {
        return;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &mut *map.cast::<SpatialMap<u64>>() };
    map.rebuild();
}

/// Number of elements currently stored in the map. Returns `0` when `map` is
/// null. Result is clamped to `i32::MAX` for absurdly large collections.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_len(map: *const c_void) -> i32 {
    if map.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &*map.cast::<SpatialMap<u64>>() };
    map.len().min(i32::MAX as usize) as i32
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` on a null
/// `map` or an empty buffer, and `0` with the last error set when `buf_len` is
/// negative or `out_buf` is null or misaligned while `buf_len > 0`.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`; `out_buf` is null or points
/// to `buf_len` writable `u64` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_query_aabb(
    map: *const c_void,
    query: FfiAabb3D,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_len` writable values.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if map.is_null() || out.is_empty() {
        return 0;
    }
    if !validate_aabb(query) {
        return 0;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &*map.cast::<SpatialMap<u64>>() };
    fill(out, map.query_aabb(aabb_from_ffi(query)).copied())
}

/// Find all elements whose AABBs overlap a sphere. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` on a null
/// `map` or an empty buffer, and `0` with the last error set when `buf_len` is
/// negative or `out_buf` is null or misaligned while `buf_len > 0`.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`; `out_buf` is null or points
/// to `buf_len` writable `u64` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_query_sphere(
    map: *const c_void,
    center: Vec3,
    radius: f32,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_len` writable values.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if map.is_null() || out.is_empty() {
        return 0;
    }
    if !vec3_is_finite(center) {
        set_last_error("sphere center must contain only finite values");
        return 0;
    }
    if !validate_non_negative_radius(radius) {
        return 0;
    }
    // SAFETY: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = unsafe { &*map.cast::<SpatialMap<u64>>() };
    fill(out, map.query_sphere(center, radius).copied())
}
