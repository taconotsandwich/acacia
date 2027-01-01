use std::num::NonZeroU32;

use crate::ffi_types::{
    FfiAabb3D, FfiFrustum, FfiNearestResult2D, FfiNearestResult3D, FfiRayHit, FfiRect, FfiSpatialHandle,
};
use acacia_collections::{SpatialHandle, SpatialMap2D, SpatialMap3D, SpatialMapConfig2D, SpatialMapConfig3D};
use acacia_core::{Frustum, Plane, Vector2, Vector3};
use acacia_ffi_abi::SyncHandleTable;
use acacia_ffi_abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

use super::{
    aabb_from_ffi, fill, nearest_2d_to_ffi, nearest_3d_to_ffi, ray_hit_to_ffi, read_pairs, rect_from_ffi,
    validate_aabb, validate_non_negative_radius, validate_ray_2d, validate_ray_3d, validate_rect, vec2_is_finite,
    vec3_is_finite,
};

static MAPS: SyncHandleTable<SpatialMap3D<u64>> = SyncHandleTable::new();
static MAPS_2D: SyncHandleTable<SpatialMap2D<u64>> = SyncHandleTable::new();

fn spatial_handle_from_ffi(h: FfiSpatialHandle) -> SpatialHandle {
    acacia_collections::engine::spatial_handle_from_raw_parts(h.index, h.generation)
}

fn spatial_handle_to_ffi(h: SpatialHandle) -> FfiSpatialHandle {
    let (index, generation) = acacia_collections::engine::spatial_handle_into_raw_parts(h);
    FfiSpatialHandle { index, generation }
}

/// Allocate a new `SpatialMap3D<u64>` with the given root bounds and
/// subdivision configuration. Returns its handle, or `0` with the reason as
/// the last error; dispose with [`acacia_collections_spatial_map3d_dispose`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_new(
    bounds: FfiAabb3D,
    max_leaf_elements: u32,
    max_depth: u32,
) -> u64 {
    acacia_ffi_abi::guard(|| {
        if !validate_aabb(bounds) {
            return 0;
        }
        let Some(max_leaf_elements) = NonZeroU32::new(max_leaf_elements) else {
            set_last_error("max leaf elements must be positive");
            return 0;
        };
        let config = SpatialMapConfig3D::default()
            .with_bounds(aabb_from_ffi(bounds))
            .with_max_leaf_elements(max_leaf_elements)
            .with_max_depth(max_depth);
        MAPS.insert_or_error(SpatialMap3D::new(config), "every container handle is in use")
    })
}

/// Free a `SpatialMap3D<u64>` previously returned by
/// [`acacia_collections_spatial_map3d_new`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_dispose(map: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = MAPS.remove(map);
    })
}

/// Insert `value` with bounding box `aabb` into the map. Writes the resulting
/// stable handle to `out_handle`. Returns `true` on success, `false` when
/// `map` is not live or `out_handle` is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_insert(
    map: u64,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: Out<'_, FfiSpatialHandle>,
) -> bool {
    acacia_ffi_abi::guard(|| {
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

/// Insert `count` (aabb, value) pairs given as parallel arrays. Returns
/// `true` on success. Returns `false` and inserts nothing when `map` is not
/// live, and with the last error set when `count` is negative, an input is
/// null or misaligned while `count > 0`, or an AABB is invalid.
///
/// # Safety
///
/// `aabbs` is null or points to `count` readable `FfiAabb3D` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map3d_insert_batch(
    map: u64,
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, |map| {
            // SAFETY: C# passes `aabbs` and `values` as `count` readable items each.
            let Some(elements) = (unsafe { read_pairs("aabbs", aabbs, values, count, validate_aabb, aabb_from_ffi) })
            else {
                return false;
            };
            map.insert_batch(elements);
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
pub extern "C" fn acacia_collections_spatial_map3d_remove(
    map: u64,
    handle: FfiSpatialHandle,
    out_value: Out<'_, u64>,
) -> bool {
    acacia_ffi_abi::guard(|| {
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

/// Update the AABB of an existing element. Returns whether the element was
/// found: `false` for a stale element handle, an invalid AABB (with the
/// last error set) or a `map` that is not live, which change nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_update(
    map: u64,
    handle: FfiSpatialHandle,
    new_aabb: FfiAabb3D,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, |map| {
            validate_aabb(new_aabb) && map.update(spatial_handle_from_ffi(handle), aabb_from_ffi(new_aabb))
        })
        .unwrap_or(false)
    })
}

/// Remove all elements from the map. No-op when `map` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_clear(map: u64) {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, SpatialMap3D::clear);
    })
}

/// Rebuild the map from its current live element set. Every element
/// handle stays good. No-op when `map` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_rebuild(map: u64) {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, SpatialMap3D::rebuild);
    })
}

/// Number of elements currently stored in the map. Returns `0` when `map` is
/// not live. Result is clamped to `i32::MAX` for absurdly large collections.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_len(map: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, |map| map.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `map` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or `query` is invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map3d_query_aabb(
    map: u64,
    query: FfiAabb3D,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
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
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `map` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or the sphere is invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map3d_query_sphere(
    map: u64,
    center: Vector3,
    radius: f32,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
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

/// Find all elements whose AABBs intersect a frustum of six inward-facing
/// planes. Writes up to `buf_len` values to `out_buf` and returns the total
/// match count, which exceeds `buf_len` when some did not fit. Returns `0`
/// when `map` is not live, and `0` with the last error set when `buf_len` is
/// negative, `out_buf` is null or misaligned while `buf_len > 0`, or a plane
/// is not finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map3d_query_frustum(
    map: u64,
    frustum: FfiFrustum,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        MAPS.with_mut(map, |map| {
            let Some(frustum) = frustum_from_ffi(frustum) else {
                set_last_error("frustum planes must contain only finite values");
                return 0;
            };
            fill(out, map.query_frustum(&frustum).copied())
        })
        .unwrap_or(0)
    })
}

/// Find all elements whose AABBs contain `point`. Writes up to `buf_len`
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `map` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or `point` is not finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map3d_query_point(
    map: u64,
    point: Vector3,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        MAPS.with_mut(map, |map| {
            if !vec3_is_finite(point) {
                set_last_error("point must contain only finite values");
                return 0;
            }
            fill(out, map.query_point(point).copied())
        })
        .unwrap_or(0)
    })
}

/// Cast a ray through the map and write the first element it hits, the one
/// whose AABB it enters soonest, to `out_hit`. Returns `true` when it
/// hits one; `false` when it hits nothing or `map` is not live, and `false`
/// with the last error set when `out_hit` is null or the ray is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_raycast(
    map: u64,
    origin: Vector3,
    direction: Vector3,
    max_distance: f32,
    out_hit: Out<'_, FfiRayHit>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, |map| {
            if out_hit.is_null() {
                report("out_hit", ArgError::Null { len: None });
                return false;
            }
            if !validate_ray_3d(origin, direction, max_distance) {
                return false;
            }
            match map.raycast(origin, direction, max_distance) {
                Some(hit) => {
                    out_hit.write(ray_hit_to_ffi(hit));
                    true
                }
                None => false,
            }
        })
        .unwrap_or(false)
    })
}

/// Write the element whose AABB comes closest to `point` to
/// `out_result`, with the closest point of that AABB and its squared
/// distance. Returns `true` when the map holds an element; `false` when it
/// is empty or `map` is not live, and `false` with the last error set when
/// `out_result` is null or `point` is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map3d_nearest(
    map: u64,
    point: Vector3,
    out_result: Out<'_, FfiNearestResult3D>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS.with_mut(map, |map| {
            if out_result.is_null() {
                report("out_result", ArgError::Null { len: None });
                return false;
            }
            if !vec3_is_finite(point) {
                set_last_error("point must contain only finite values");
                return false;
            }
            match map.nearest(point) {
                Some(result) => {
                    out_result.write(nearest_3d_to_ffi(result));
                    true
                }
                None => false,
            }
        })
        .unwrap_or(false)
    })
}

/// The frustum the planes describe, or `None` when a plane is not finite.
fn frustum_from_ffi(f: FfiFrustum) -> Option<Frustum> {
    let planes = [f.left, f.right, f.bottom, f.top, f.near, f.far];
    if !planes.iter().all(|p| vec3_is_finite(p.normal) && p.d.is_finite()) {
        return None;
    }
    Some(acacia_core::engine::frustum(planes.map(|p| Plane::new(p.normal, p.d))))
}

/// Allocate a new `SpatialMap2D<u64>` with the given root bounds and
/// subdivision configuration. Returns its handle, or `0` with the reason as
/// the last error; dispose with [`acacia_collections_spatial_map2d_dispose`].
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_new(bounds: FfiRect, max_leaf_elements: u32, max_depth: u32) -> u64 {
    acacia_ffi_abi::guard(|| {
        if !validate_rect(bounds) {
            return 0;
        }
        let Some(max_leaf_elements) = NonZeroU32::new(max_leaf_elements) else {
            set_last_error("max leaf elements must be positive");
            return 0;
        };
        let config = SpatialMapConfig2D::default()
            .with_bounds(rect_from_ffi(bounds))
            .with_max_leaf_elements(max_leaf_elements)
            .with_max_depth(max_depth);
        MAPS_2D.insert_or_error(SpatialMap2D::new(config), "every container handle is in use")
    })
}

/// Free a `SpatialMap2D<u64>` previously returned by
/// [`acacia_collections_spatial_map2d_new`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_dispose(map: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = MAPS_2D.remove(map);
    })
}

/// Insert `value` with rectangle `rect` into the map. Writes the resulting
/// stable handle to `out_handle`. Returns `true` on success, `false` when
/// `map` is not live, `out_handle` is null or `rect` is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_insert(
    map: u64,
    rect: FfiRect,
    value: u64,
    out_handle: Out<'_, FfiSpatialHandle>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| {
                if out_handle.is_null() {
                    report("out_handle", ArgError::Null { len: None });
                    return false;
                }
                if !validate_rect(rect) {
                    return false;
                }
                let handle = map.insert(rect_from_ffi(rect), value);
                out_handle.write(spatial_handle_to_ffi(handle));
                true
            })
            .unwrap_or(false)
    })
}

/// Insert `count` (rect, value) pairs given as parallel arrays. Returns
/// `true` on success. Returns `false` and inserts nothing when `map` is not
/// live, and with the last error set when `count` is negative, an input is
/// null or misaligned while `count > 0`, or a rectangle is invalid.
///
/// # Safety
///
/// `rects` is null or points to `count` readable `FfiRect` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map2d_insert_batch(
    map: u64,
    rects: *const FfiRect,
    values: *const u64,
    count: i32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| {
                // SAFETY: C# passes `rects` and `values` as `count` readable items each.
                let Some(elements) =
                    (unsafe { read_pairs("rects", rects, values, count, validate_rect, rect_from_ffi) })
                else {
                    return false;
                };
                map.insert_batch(elements);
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
pub extern "C" fn acacia_collections_spatial_map2d_remove(
    map: u64,
    handle: FfiSpatialHandle,
    out_value: Out<'_, u64>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| {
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

/// Update the rectangle of an existing element. Returns whether the element was
/// found: `false` for a stale element handle, an invalid rectangle (with the
/// last error set) or a `map` that is not live, which change nothing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_update(
    map: u64,
    handle: FfiSpatialHandle,
    new_rect: FfiRect,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| {
                validate_rect(new_rect) && map.update(spatial_handle_from_ffi(handle), rect_from_ffi(new_rect))
            })
            .unwrap_or(false)
    })
}

/// Remove all elements from the map. No-op when `map` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_clear(map: u64) {
    acacia_ffi_abi::guard(|| {
        MAPS_2D.with_mut(map, SpatialMap2D::clear);
    })
}

/// Rebuild the map from its current live element set. Every element
/// handle stays good. No-op when `map` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_rebuild(map: u64) {
    acacia_ffi_abi::guard(|| {
        MAPS_2D.with_mut(map, SpatialMap2D::rebuild);
    })
}

/// Number of elements currently stored in the map. Returns `0` when `map` is
/// not live. Result is clamped to `i32::MAX` for absurdly large collections.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_len(map: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| map.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Find all elements whose rectangles overlap `query`. Writes up to
/// `buf_len` values to `out_buf` and returns the total match count, which
/// exceeds `buf_len` when some did not fit. Returns `0` when `map` is not
/// live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or `query` is
/// invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map2d_query_rect(
    map: u64,
    query: FfiRect,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        MAPS_2D
            .with_mut(map, |map| {
                if !validate_rect(query) {
                    return 0;
                }
                fill(out, map.query_rect(rect_from_ffi(query)).copied())
            })
            .unwrap_or(0)
    })
}

/// Find all elements whose rectangles overlap a circle. Writes up to
/// `buf_len` values to `out_buf` and returns the total match count, which
/// exceeds `buf_len` when some did not fit. Returns `0` when `map` is not
/// live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or the circle is
/// invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map2d_query_circle(
    map: u64,
    center: Vector2,
    radius: f32,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        MAPS_2D
            .with_mut(map, |map| {
                if !vec2_is_finite(center) {
                    set_last_error("circle center must contain only finite values");
                    return 0;
                }
                if !validate_non_negative_radius(radius) {
                    return 0;
                }
                fill(out, map.query_circle(center, radius).copied())
            })
            .unwrap_or(0)
    })
}

/// Find all elements whose rectangles contain `point`. Writes up to `buf_len`
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `map` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or `point` is not finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_spatial_map2d_query_point(
    map: u64,
    point: Vector2,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable values.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        MAPS_2D
            .with_mut(map, |map| {
                if !vec2_is_finite(point) {
                    set_last_error("point must contain only finite values");
                    return 0;
                }
                fill(out, map.query_point(point).copied())
            })
            .unwrap_or(0)
    })
}

/// Cast a ray through the map and write the first element it hits, the one
/// whose rectangle it enters soonest, to `out_hit`. Returns `true` when it
/// hits one; `false` when it hits nothing or `map` is not live, and `false`
/// with the last error set when `out_hit` is null or the ray is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_raycast(
    map: u64,
    origin: Vector2,
    direction: Vector2,
    max_distance: f32,
    out_hit: Out<'_, FfiRayHit>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| {
                if out_hit.is_null() {
                    report("out_hit", ArgError::Null { len: None });
                    return false;
                }
                if !validate_ray_2d(origin, direction, max_distance) {
                    return false;
                }
                match map.raycast(origin, direction, max_distance) {
                    Some(hit) => {
                        out_hit.write(ray_hit_to_ffi(hit));
                        true
                    }
                    None => false,
                }
            })
            .unwrap_or(false)
    })
}

/// Write the element whose rectangle comes closest to `point` to
/// `out_result`, with the closest point of that rectangle and its squared
/// distance. Returns `true` when the map holds an element; `false` when it
/// is empty or `map` is not live, and `false` with the last error set when
/// `out_result` is null or `point` is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_spatial_map2d_nearest(
    map: u64,
    point: Vector2,
    out_result: Out<'_, FfiNearestResult2D>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        MAPS_2D
            .with_mut(map, |map| {
                if out_result.is_null() {
                    report("out_result", ArgError::Null { len: None });
                    return false;
                }
                if !vec2_is_finite(point) {
                    set_last_error("point must contain only finite values");
                    return false;
                }
                match map.nearest(point) {
                    Some(result) => {
                        out_result.write(nearest_2d_to_ffi(result));
                        true
                    }
                    None => false,
                }
            })
            .unwrap_or(false)
    })
}
