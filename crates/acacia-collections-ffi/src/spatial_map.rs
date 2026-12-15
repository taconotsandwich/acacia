use crate::ffi_types::FfiAabb3D;
use crate::ffi_types::FfiSpatialHandle;
use acacia_collections::{SpatialHandle, SpatialMap, SpatialMapConfig};
use acacia_scripting_core::abi::SyncHandleTable;
use acacia_scripting_core::abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use glam::Vec3;

use super::{aabb_from_ffi, fill, validate_aabb, validate_non_negative_radius, vec3_is_finite};

static MAPS: SyncHandleTable<SpatialMap<u64>> = SyncHandleTable::new();

fn spatial_handle_from_ffi(h: FfiSpatialHandle) -> SpatialHandle {
    SpatialHandle::from_raw_parts(h.index, h.generation)
}

fn spatial_handle_to_ffi(h: SpatialHandle) -> FfiSpatialHandle {
    let (index, generation) = h.into_raw_parts();
    FfiSpatialHandle { index, generation }
}

/// Allocate a new `SpatialMap<u64>` with the given root bounds and
/// subdivision configuration. Returns its handle, or `0` with the reason as
/// the last error; dispose with [`acacia_collections_spatial_map_dispose`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_new(bounds: FfiAabb3D, max_leaf_elements: u32, max_depth: u32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        if !validate_aabb(bounds) {
            return 0;
        }
        if max_leaf_elements == 0 {
            set_last_error("max leaf elements must be positive");
            return 0;
        }
        let config = SpatialMapConfig {
            bounds: aabb_from_ffi(bounds),
            max_leaf_elements,
            max_depth,
        };
        MAPS.insert_or_error(SpatialMap::new(config), "every container handle is in use")
    })
}

/// Free a `SpatialMap<u64>` previously returned by
/// [`acacia_collections_spatial_map_new`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_dispose(map: u64) {
    acacia_scripting_core::abi::guard(|| {
        let _ = MAPS.remove(map);
    })
}

/// Insert `value` with bounding box `aabb` into the map. Writes the resulting
/// stable handle to `out_handle`. Returns `true` on success, `false` when
/// `map` is not live or `out_handle` is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_insert(
    map: u64,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: Out<'_, FfiSpatialHandle>,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        MAPS.with_mut(map, |map| {
            if out_handle.is_null() {
                report("out_handle", ArgError::Null { len: None });
                return false;
            }
            if !validate_aabb(aabb) {
                return false;
            }
            let handle = map.insert(aabb_from_ffi(aabb), value);
            out_handle.write(spatial_handle_to_ffi(handle));
            true
        })
        .unwrap_or(false)
    })
}

/// Remove the element identified by `handle`. Returns `true` if an element was
/// removed; writes the removed value to `out_value` when true. Returns `false`
/// for stale element handles, a `map` that is not live, or a null
/// `out_value`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_remove(
    map: u64,
    handle: FfiSpatialHandle,
    out_value: Out<'_, u64>,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        MAPS.with_mut(map, |map| {
            if out_value.is_null() {
                report("out_value", ArgError::Null { len: None });
                return false;
            }
            match map.remove(spatial_handle_from_ffi(handle)) {
                Some(value) => {
                    out_value.write(value);
                    true
                }
                None => false,
            }
        })
        .unwrap_or(false)
    })
}

/// Update the AABB of an existing element. No-op for stale element handles
/// or a `map` that is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_update(map: u64, handle: FfiSpatialHandle, new_aabb: FfiAabb3D) {
    acacia_scripting_core::abi::guard(|| {
        MAPS.with_mut(map, |map| {
            if validate_aabb(new_aabb) {
                map.update(spatial_handle_from_ffi(handle), aabb_from_ffi(new_aabb));
            }
        });
    })
}

/// Remove all elements from the map. No-op when `map` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_clear(map: u64) {
    acacia_scripting_core::abi::guard(|| {
        MAPS.with_mut(map, SpatialMap::clear);
    })
}

/// Rebuild the map from its current live element set. Invalidates all
/// outstanding element handles. No-op when `map` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_rebuild(map: u64) {
    acacia_scripting_core::abi::guard(|| {
        MAPS.with_mut(map, SpatialMap::rebuild);
    })
}

/// Number of elements currently stored in the map. Returns `0` when `map` is
/// not live. Result is clamped to `i32::MAX` for absurdly large collections.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map_len(map: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        MAPS.with_mut(map, |map| map.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` when `map`
/// is not live or the buffer is empty, and `0` with the last error set when
/// `buf_len` is negative or `out_buf` is null or misaligned while
/// `buf_len > 0`.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_query_aabb(
    map: u64,
    query: FfiAabb3D,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }
        MAPS.with_mut(map, |map| {
            if !validate_aabb(query) {
                return 0;
            }
            fill(out, map.query_aabb(aabb_from_ffi(query)).copied())
        })
        .unwrap_or(0)
    })
}

/// Find all elements whose AABBs overlap a sphere. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` when `map`
/// is not live or the buffer is empty, and `0` with the last error set when
/// `buf_len` is negative or `out_buf` is null or misaligned while
/// `buf_len > 0`.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map_query_sphere(
    map: u64,
    center: Vec3,
    radius: f32,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        if out.is_empty() {
            return 0;
        }
        MAPS.with_mut(map, |map| {
            if !vec3_is_finite(center) {
                set_last_error("sphere center must contain only finite values");
                return 0;
            }
            if !validate_non_negative_radius(radius) {
                return 0;
            }
            fill(out, map.query_sphere(center, radius).copied())
        })
        .unwrap_or(0)
    })
}
