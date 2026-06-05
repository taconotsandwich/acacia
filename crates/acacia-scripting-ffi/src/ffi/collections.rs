//! FFI wrappers for the spatial container types in `acacia-collections`.
//!
//! Each spatial type (`SpatialMap`, `KdTree`, `BvhTree`) is exposed as an
//! opaque `*mut c_void` handle. The C# side owns the lifetime via the
//! `*_dispose` calls; calling `*_dispose` exactly once is required to avoid
//! leaks (or to avoid double-free).
//!
//! All container methods specialize `T = u64` here. The C# side marshals
//! generic `T: unmanaged` by reinterpreting the caller-owned buffers as
//! contiguous `u64` slots; that work lives in the managed wrapper.

use std::ffi::c_void;

use acacia_collections::{
    Aabb, BvhHandle, BvhTree, KdTree, SpatialHandle, SpatialMap, SpatialMapConfig,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiAabb, FfiBvhHandle, FfiNearestResult, FfiRayHit, FfiSpatialHandle};
use glam::Vec3;

// ---------------------------------------------------------------------------
// Small conversion helpers
// ---------------------------------------------------------------------------

fn aabb_from_ffi(a: FfiAabb) -> Aabb {
    Aabb::from_min_max(a.min, a.max)
}

fn vec3_is_finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

fn vec3_is_nonzero(v: Vec3) -> bool {
    v.x != 0.0 || v.y != 0.0 || v.z != 0.0
}

fn validate_aabb(a: FfiAabb) -> bool {
    if !vec3_is_finite(a.min) || !vec3_is_finite(a.max) {
        set_last_error("AABB bounds must contain only finite values");
        return false;
    }
    if a.min.x > a.max.x || a.min.y > a.max.y || a.min.z > a.max.z {
        set_last_error("AABB min must be <= max componentwise");
        return false;
    }
    true
}

fn validate_non_negative_radius(radius: f32) -> bool {
    if !radius.is_finite() || radius < 0.0 {
        set_last_error("radius must be finite and non-negative");
        return false;
    }
    true
}

fn spatial_handle_from_ffi(h: FfiSpatialHandle) -> SpatialHandle {
    SpatialHandle::from_raw_parts(h.index, h.generation)
}

fn spatial_handle_to_ffi(h: SpatialHandle) -> FfiSpatialHandle {
    let (index, generation) = h.into_raw_parts();
    FfiSpatialHandle { index, generation }
}

fn bvh_handle_from_ffi(h: FfiBvhHandle) -> BvhHandle {
    BvhHandle::from_raw_parts(h.index, h.generation)
}

fn bvh_handle_to_ffi(h: BvhHandle) -> FfiBvhHandle {
    let (index, generation) = h.into_raw_parts();
    FfiBvhHandle { index, generation }
}

// ---------------------------------------------------------------------------
// SpatialMap
// ---------------------------------------------------------------------------

/// Allocate a new `SpatialMap<u64>` with the given root bounds and
/// subdivision configuration. Returns an opaque handle; dispose with
/// [`acacia_collections_spatial_map_dispose`].
#[no_mangle]
pub extern "C" fn acacia_collections_spatial_map_new(
    bounds: FfiAabb,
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
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_dispose(map: *mut c_void) {
    if map.is_null() {
        return;
    }
    // Safety: contract above ensures `map` is a unique owned pointer.
    drop(Box::from_raw(map.cast::<SpatialMap<u64>>()));
}

/// Insert `value` with bounding box `aabb` into the map. Writes the resulting
/// stable handle to `out_handle`. Returns `true` on success, `false` when
/// `map` or `out_handle` is null.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`; `out_handle` must point to a
/// writable `FfiSpatialHandle`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_insert(
    map: *mut c_void,
    aabb: FfiAabb,
    value: u64,
    out_handle: *mut FfiSpatialHandle,
) -> bool {
    if map.is_null() || out_handle.is_null() {
        return false;
    }
    if !validate_aabb(aabb) {
        return false;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &mut *map.cast::<SpatialMap<u64>>();
    let handle = map.insert(aabb_from_ffi(aabb), value);
    // Safety: caller guarantees `out_handle` is writable.
    *out_handle = spatial_handle_to_ffi(handle);
    true
}

/// Remove the element identified by `handle`. Returns `true` if an element was
/// removed; writes the removed value to `out_value` when true. Returns `false`
/// for stale handles or null `map`/`out_value`.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`; `out_value` must point to a
/// writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_remove(
    map: *mut c_void,
    handle: FfiSpatialHandle,
    out_value: *mut u64,
) -> bool {
    if map.is_null() || out_value.is_null() {
        return false;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &mut *map.cast::<SpatialMap<u64>>();
    match map.remove(spatial_handle_from_ffi(handle)) {
        Some(value) => {
            // Safety: caller guarantees `out_value` is writable.
            *out_value = value;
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
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_update(
    map: *mut c_void,
    handle: FfiSpatialHandle,
    new_aabb: FfiAabb,
) {
    if map.is_null() {
        return;
    }
    if !validate_aabb(new_aabb) {
        return;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &mut *map.cast::<SpatialMap<u64>>();
    map.update(spatial_handle_from_ffi(handle), aabb_from_ffi(new_aabb));
}

/// Remove all elements from the map. No-op when `map` is null.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_clear(map: *mut c_void) {
    if map.is_null() {
        return;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &mut *map.cast::<SpatialMap<u64>>();
    map.clear();
}

/// Rebuild the map from its current live element set. Invalidates all
/// outstanding handles. No-op when `map` is null.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_rebuild(map: *mut c_void) {
    if map.is_null() {
        return;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &mut *map.cast::<SpatialMap<u64>>();
    map.rebuild();
}

/// Number of elements currently stored in the map. Returns `0` when `map` is
/// null. Result is clamped to `i32::MAX` for absurdly large collections.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_len(map: *const c_void) -> i32 {
    if map.is_null() {
        return 0;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &*map.cast::<SpatialMap<u64>>();
    map.len().min(i32::MAX as usize) as i32
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` on null
/// pointers or non-positive `buf_len`.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `u64` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_query_aabb(
    map: *const c_void,
    query: FfiAabb,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    if map.is_null() || out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    if !validate_aabb(query) {
        return 0;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &*map.cast::<SpatialMap<u64>>();
    // Safety: caller guarantees `out_buf` has at least `buf_len` writable
    // `u64` elements.
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
    let mut count = 0usize;
    for v in map.query_aabb(aabb_from_ffi(query)) {
        if count >= slice.len() {
            break;
        }
        slice[count] = *v;
        count += 1;
    }
    count as i32
}

/// Find all elements whose AABBs overlap a sphere. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` on null
/// pointers or non-positive `buf_len`.
///
/// # Safety
///
/// `map` must point to a live `SpatialMap<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `u64` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_spatial_map_query_sphere(
    map: *const c_void,
    center: Vec3,
    radius: f32,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    if map.is_null() || out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    if !vec3_is_finite(center) {
        set_last_error("sphere center must contain only finite values");
        return 0;
    }
    if !validate_non_negative_radius(radius) {
        return 0;
    }
    // Safety: caller guarantees `map` is a live `SpatialMap<u64>` pointer.
    let map = &*map.cast::<SpatialMap<u64>>();
    // Safety: caller guarantees `out_buf` has at least `buf_len` writable
    // `u64` elements.
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
    let mut count = 0usize;
    for v in map.query_sphere(center, radius) {
        if count >= slice.len() {
            break;
        }
        slice[count] = *v;
        count += 1;
    }
    count as i32
}

// ---------------------------------------------------------------------------
// KdTree
// ---------------------------------------------------------------------------

/// Build a `KdTree<u64>` from `count` (point, value) pairs given as parallel
/// arrays. Returns an opaque handle; dispose with
/// [`acacia_collections_kd_tree_dispose`]. Returns null when `count <= 0` or
/// either input pointer is null (in which case an empty tree is *not*
/// allocated to signal the argument error).
///
/// # Safety
///
/// `points` must point to a readable array of at least `count` `Vec3`
/// elements; `values` must point to a readable array of at least `count` `u64`
/// elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_kd_tree_build(
    points: *const Vec3,
    values: *const u64,
    count: i32,
) -> *mut c_void {
    if count < 0 {
        return std::ptr::null_mut();
    }
    if count > 0 && (points.is_null() || values.is_null()) {
        return std::ptr::null_mut();
    }
    let len = count as usize;
    // Safety: caller guarantees `points`/`values` arrays of `len` elements.
    let pts = if len == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(points, len)
    };
    let vals = if len == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(values, len)
    };
    if pts.iter().any(|p| !vec3_is_finite(*p)) {
        set_last_error("kd-tree points must contain only finite values");
        return std::ptr::null_mut();
    }
    let iter = pts.iter().zip(vals.iter()).map(|(p, v)| (*p, *v));
    let tree: Box<KdTree<u64>> = Box::new(KdTree::build(iter));
    Box::into_raw(tree).cast::<c_void>()
}

/// Free a `KdTree<u64>` previously returned by
/// [`acacia_collections_kd_tree_build`]. Safe to call with null (no-op).
///
/// # Safety
///
/// `tree` must either be null or have been returned by a prior call to
/// [`acacia_collections_kd_tree_build`] and not yet disposed.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_kd_tree_dispose(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // Safety: contract above ensures `tree` is a unique owned pointer.
    drop(Box::from_raw(tree.cast::<KdTree<u64>>()));
}

/// Number of points stored in the tree. Returns `0` when `tree` is null.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_kd_tree_len(tree: *const c_void) -> i32 {
    if tree.is_null() {
        return 0;
    }
    // Safety: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = &*tree.cast::<KdTree<u64>>();
    tree.len().min(i32::MAX as usize) as i32
}

/// Find the nearest point to `query`. Returns `true` if a result was written
/// to `out_result`; `false` if `tree`/`out_result` is null or the tree is
/// empty.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`; `out_result` must point to a
/// writable `FfiNearestResult`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_kd_tree_nearest(
    tree: *const c_void,
    query: Vec3,
    out_result: *mut FfiNearestResult,
) -> bool {
    if tree.is_null() || out_result.is_null() {
        return false;
    }
    if !vec3_is_finite(query) {
        set_last_error("kd-tree query must contain only finite values");
        return false;
    }
    // Safety: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = &*tree.cast::<KdTree<u64>>();
    match tree.nearest(query) {
        Some(r) => {
            // Safety: caller guarantees `out_result` is writable.
            *out_result = FfiNearestResult {
                value: *r.value,
                position: r.position,
                distance_sq: r.distance_sq,
            };
            true
        }
        None => false,
    }
}

/// Find the `k` nearest points to `query`, ordered by ascending squared
/// distance. Writes up to `min(k, buf_len)` results to `out_buf` and returns
/// the number written.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `FfiNearestResult` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_kd_tree_k_nearest(
    tree: *const c_void,
    query: Vec3,
    k: i32,
    out_buf: *mut FfiNearestResult,
    buf_len: i32,
) -> i32 {
    if tree.is_null() || out_buf.is_null() || buf_len <= 0 || k <= 0 {
        if k < 0 {
            set_last_error("k must be non-negative");
        }
        return 0;
    }
    if !vec3_is_finite(query) {
        set_last_error("kd-tree query must contain only finite values");
        return 0;
    }
    // Safety: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = &*tree.cast::<KdTree<u64>>();
    let cap = (k as usize).min(buf_len as usize);
    let results = tree.k_nearest(query, cap);
    // Safety: caller guarantees `out_buf` has at least `buf_len` writable
    // `FfiNearestResult` elements; `cap <= buf_len`.
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
    let count = results.len().min(cap);
    for (i, r) in results.into_iter().take(count).enumerate() {
        slice[i] = FfiNearestResult {
            value: *r.value,
            position: r.position,
            distance_sq: r.distance_sq,
        };
    }
    count as i32
}

/// Find all points within `radius` of `query`. Writes up to `buf_len` results
/// to `out_buf` and returns the number written. Returns `0` on null pointers
/// or non-positive `buf_len`.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `FfiNearestResult` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_kd_tree_within_radius(
    tree: *const c_void,
    query: Vec3,
    radius: f32,
    out_buf: *mut FfiNearestResult,
    buf_len: i32,
) -> i32 {
    if tree.is_null() || out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    if !vec3_is_finite(query) {
        set_last_error("kd-tree query must contain only finite values");
        return 0;
    }
    if !validate_non_negative_radius(radius) {
        return 0;
    }
    // Safety: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = &*tree.cast::<KdTree<u64>>();
    // Safety: caller guarantees `out_buf` has at least `buf_len` writable
    // `FfiNearestResult` elements.
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
    let mut count = 0usize;
    for r in tree.within_radius(query, radius) {
        if count >= slice.len() {
            break;
        }
        slice[count] = FfiNearestResult {
            value: *r.value,
            position: r.position,
            distance_sq: r.distance_sq,
        };
        count += 1;
    }
    count as i32
}

// ---------------------------------------------------------------------------
// BvhTree
// ---------------------------------------------------------------------------

/// Build a `BvhTree<u64>` from `count` (aabb, value) pairs given as parallel
/// arrays. Returns an opaque handle; dispose with
/// [`acacia_collections_bvh_tree_dispose`]. Returns null on argument errors
/// (negative count or null input with non-zero count).
///
/// # Safety
///
/// `aabbs` must point to a readable array of at least `count` `FfiAabb`
/// elements; `values` must point to a readable array of at least `count`
/// `u64` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_build(
    aabbs: *const FfiAabb,
    values: *const u64,
    count: i32,
) -> *mut c_void {
    if count < 0 {
        return std::ptr::null_mut();
    }
    if count > 0 && (aabbs.is_null() || values.is_null()) {
        return std::ptr::null_mut();
    }
    let len = count as usize;
    // Safety: caller guarantees the input arrays cover `len` elements.
    let aabbs_slice = if len == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(aabbs, len)
    };
    let values_slice = if len == 0 {
        &[][..]
    } else {
        std::slice::from_raw_parts(values, len)
    };
    if aabbs_slice.iter().any(|a| !validate_aabb(*a)) {
        return std::ptr::null_mut();
    }
    let iter = aabbs_slice
        .iter()
        .zip(values_slice.iter())
        .map(|(a, v)| (aabb_from_ffi(*a), *v));
    let tree: Box<BvhTree<u64>> = Box::new(BvhTree::build(iter));
    Box::into_raw(tree).cast::<c_void>()
}

/// Free a `BvhTree<u64>` previously returned by
/// [`acacia_collections_bvh_tree_build`]. Safe to call with null (no-op).
///
/// # Safety
///
/// `tree` must either be null or have been returned by a prior call to
/// [`acacia_collections_bvh_tree_build`] and not yet disposed.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_dispose(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // Safety: contract above ensures `tree` is a unique owned pointer.
    drop(Box::from_raw(tree.cast::<BvhTree<u64>>()));
}

/// Number of elements currently stored in the BVH. Returns `0` when `tree` is
/// null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_len(tree: *const c_void) -> i32 {
    if tree.is_null() {
        return 0;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &*tree.cast::<BvhTree<u64>>();
    tree.len().min(i32::MAX as usize) as i32
}

/// Insert an element. Writes the stable handle to `out_handle` and returns
/// `true` on success. Triggers a BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_handle` must point to a
/// writable `FfiBvhHandle`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_insert(
    tree: *mut c_void,
    aabb: FfiAabb,
    value: u64,
    out_handle: *mut FfiBvhHandle,
) -> bool {
    if tree.is_null() || out_handle.is_null() {
        return false;
    }
    if !validate_aabb(aabb) {
        return false;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &mut *tree.cast::<BvhTree<u64>>();
    let handle = tree.insert(aabb_from_ffi(aabb), value);
    // Safety: caller guarantees `out_handle` is writable.
    *out_handle = bvh_handle_to_ffi(handle);
    true
}

/// Remove the element identified by `handle`. Returns `true` if an element
/// was removed; writes the removed value to `out_value` when true. Triggers a
/// BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_value` must point to a
/// writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_remove(
    tree: *mut c_void,
    handle: FfiBvhHandle,
    out_value: *mut u64,
) -> bool {
    if tree.is_null() || out_value.is_null() {
        return false;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &mut *tree.cast::<BvhTree<u64>>();
    match tree.remove(bvh_handle_from_ffi(handle)) {
        Some(value) => {
            // Safety: caller guarantees `out_value` is writable.
            *out_value = value;
            true
        }
        None => false,
    }
}

/// Update the AABB of an existing element. No-op for stale handles or null
/// `tree`. Triggers a BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_update(
    tree: *mut c_void,
    handle: FfiBvhHandle,
    new_aabb: FfiAabb,
) {
    if tree.is_null() {
        return;
    }
    if !validate_aabb(new_aabb) {
        return;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &mut *tree.cast::<BvhTree<u64>>();
    tree.update(bvh_handle_from_ffi(handle), aabb_from_ffi(new_aabb));
}

/// Remove all elements from the BVH. No-op when `tree` is null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_clear(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &mut *tree.cast::<BvhTree<u64>>();
    tree.clear();
}

/// Rebuild the BVH from its current live element set. No-op when `tree` is
/// null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_rebuild(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &mut *tree.cast::<BvhTree<u64>>();
    tree.rebuild();
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `u64` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_query_aabb(
    tree: *const c_void,
    query: FfiAabb,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    if tree.is_null() || out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    if !validate_aabb(query) {
        return 0;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &*tree.cast::<BvhTree<u64>>();
    // Safety: caller guarantees `out_buf` has at least `buf_len` writable
    // `u64` elements.
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
    let mut count = 0usize;
    for v in tree.query_aabb(aabb_from_ffi(query)) {
        if count >= slice.len() {
            break;
        }
        slice[count] = *v;
        count += 1;
    }
    count as i32
}

/// Cast a ray through the BVH. Writes up to `buf_len` hits to `out_buf`,
/// ordered by ascending entry distance. Returns the number written.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `FfiRayHit` elements.
#[no_mangle]
pub unsafe extern "C" fn acacia_collections_bvh_tree_raycast(
    tree: *const c_void,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    out_buf: *mut FfiRayHit,
    buf_len: i32,
) -> i32 {
    if tree.is_null() || out_buf.is_null() || buf_len <= 0 {
        return 0;
    }
    if !vec3_is_finite(origin) {
        set_last_error("ray origin must contain only finite values");
        return 0;
    }
    if !vec3_is_finite(direction) || !vec3_is_nonzero(direction) {
        set_last_error("ray direction must be finite and non-zero");
        return 0;
    }
    if !max_distance.is_finite() || max_distance <= 0.0 {
        set_last_error("max distance must be finite and positive");
        return 0;
    }
    // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = &*tree.cast::<BvhTree<u64>>();
    // Safety: caller guarantees `out_buf` has at least `buf_len` writable
    // `FfiRayHit` elements.
    let slice = std::slice::from_raw_parts_mut(out_buf, buf_len as usize);
    let mut count = 0usize;
    for h in tree.raycast(origin, direction, max_distance) {
        if count >= slice.len() {
            break;
        }
        slice[count] = FfiRayHit {
            value: *h.value,
            distance: h.distance,
        };
        count += 1;
    }
    count as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ffi_aabb(min: Vec3, max: Vec3) -> FfiAabb {
        FfiAabb { min, max }
    }

    fn unit_aabb_at(center: Vec3) -> FfiAabb {
        ffi_aabb(center - Vec3::splat(0.5), center + Vec3::splat(0.5))
    }

    #[test]
    fn spatial_map_null_safe_ops() {
        // All ops accept null with defined behavior.
        unsafe {
            acacia_collections_spatial_map_dispose(std::ptr::null_mut());
            acacia_collections_spatial_map_clear(std::ptr::null_mut());
            acacia_collections_spatial_map_rebuild(std::ptr::null_mut());
            assert_eq!(acacia_collections_spatial_map_len(std::ptr::null()), 0);
            let mut handle = FfiSpatialHandle {
                index: 0,
                generation: 0,
            };
            assert!(!acacia_collections_spatial_map_insert(
                std::ptr::null_mut(),
                unit_aabb_at(Vec3::ZERO),
                42,
                &mut handle,
            ));
        }
    }

    #[test]
    fn kd_tree_build_empty_is_ok() {
        unsafe {
            let tree = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), 0);
            assert!(!tree.is_null(), "empty kd-tree should still allocate");
            assert_eq!(acacia_collections_kd_tree_len(tree), 0);
            acacia_collections_kd_tree_dispose(tree);
        }
    }

    #[test]
    fn kd_tree_build_negative_count_returns_null() {
        unsafe {
            let tree = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), -1);
            assert!(tree.is_null());
        }
    }

    #[test]
    fn collections_ffi_rejects_invalid_geometry_before_deref() {
        let fake = std::ptr::NonNull::<std::ffi::c_void>::dangling().as_ptr();
        let invalid_aabb = ffi_aabb(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ONE);
        let inverted_aabb = ffi_aabb(Vec3::splat(2.0), Vec3::ONE);

        assert!(acacia_collections_spatial_map_new(invalid_aabb, 4, 3).is_null());
        assert!(acacia_collections_spatial_map_new(unit_aabb_at(Vec3::ZERO), 0, 3).is_null());

        unsafe {
            let mut spatial_handle = FfiSpatialHandle {
                index: 0,
                generation: 0,
            };
            assert!(!acacia_collections_spatial_map_insert(
                fake,
                inverted_aabb,
                42,
                &mut spatial_handle,
            ));

            let mut values = [0u64; 1];
            assert_eq!(
                acacia_collections_spatial_map_query_sphere(
                    fake,
                    Vec3::new(f32::INFINITY, 0.0, 0.0),
                    1.0,
                    values.as_mut_ptr(),
                    values.len() as i32,
                ),
                0
            );
            assert_eq!(
                acacia_collections_spatial_map_query_sphere(
                    fake,
                    Vec3::ZERO,
                    f32::NAN,
                    values.as_mut_ptr(),
                    values.len() as i32,
                ),
                0
            );

            let points = [Vec3::new(0.0, f32::NAN, 0.0)];
            let values_in = [1u64];
            assert!(
                acacia_collections_kd_tree_build(points.as_ptr(), values_in.as_ptr(), 1).is_null()
            );

            let mut nearest = FfiNearestResult {
                value: 0,
                position: Vec3::ZERO,
                distance_sq: 0.0,
            };
            assert!(!acacia_collections_kd_tree_nearest(
                fake,
                Vec3::new(0.0, 0.0, f32::NAN),
                &mut nearest,
            ));
            assert_eq!(
                acacia_collections_kd_tree_k_nearest(fake, Vec3::ZERO, -1, &mut nearest, 1,),
                0
            );

            let aabbs = [invalid_aabb];
            assert!(
                acacia_collections_bvh_tree_build(aabbs.as_ptr(), values_in.as_ptr(), 1).is_null()
            );

            let mut bvh_handle = FfiBvhHandle {
                index: 0,
                generation: 0,
            };
            assert!(!acacia_collections_bvh_tree_insert(
                fake,
                invalid_aabb,
                7,
                &mut bvh_handle,
            ));

            let mut hits = [FfiRayHit {
                value: 0,
                distance: 0.0,
            }];
            assert_eq!(
                acacia_collections_bvh_tree_raycast(
                    fake,
                    Vec3::ZERO,
                    Vec3::ZERO,
                    1.0,
                    hits.as_mut_ptr(),
                    hits.len() as i32,
                ),
                0
            );
        }
    }

    #[test]
    fn bvh_tree_build_empty_is_ok() {
        unsafe {
            let tree = acacia_collections_bvh_tree_build(std::ptr::null(), std::ptr::null(), 0);
            assert!(!tree.is_null(), "empty bvh should still allocate");
            assert_eq!(acacia_collections_bvh_tree_len(tree), 0);
            acacia_collections_bvh_tree_dispose(tree);
        }
    }
}
