use crate::ffi_types::{FfiAabb3D, FfiBvhHandle, FfiNearestResult2D, FfiNearestResult3D, FfiRayHit, FfiRect};
use acacia_collections::{BvhHandle, BvhTree2D, BvhTree3D};
use acacia_core::{Vector2, Vector3};
use acacia_ffi_abi::SyncHandleTable;
use acacia_ffi_abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

use super::{
    aabb_from_ffi, fill, nearest_2d_to_ffi, nearest_3d_to_ffi, ray_hit_to_ffi, read_pairs, rect_from_ffi,
    validate_aabb, validate_non_negative_radius, validate_ray_2d, validate_ray_3d, validate_rect, vec2_is_finite,
    vec3_is_finite,
};

static TREES: SyncHandleTable<BvhTree3D<u64>> = SyncHandleTable::new();
static TREES_2D: SyncHandleTable<BvhTree2D<u64>> = SyncHandleTable::new();

fn bvh_handle_from_ffi(h: FfiBvhHandle) -> BvhHandle {
    acacia_collections::engine::bvh_handle_from_raw_parts(h.index, h.generation)
}

fn bvh_handle_to_ffi(h: BvhHandle) -> FfiBvhHandle {
    let (index, generation) = acacia_collections::engine::bvh_handle_into_raw_parts(h);
    FfiBvhHandle { index, generation }
}

/// Build a `BvhTree3D<u64>` from `count` (aabb, value) pairs given as parallel
/// arrays. Returns its handle; dispose with
/// [`acacia_collections_bvh_tree3d_dispose`]. Returns `0` when `count` is
/// negative, an input is null or misaligned while `count > 0`, or an AABB is
/// invalid; the last error says which.
///
/// # Safety
///
/// `aabbs` is null or points to `count` readable `FfiAabb3D` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_build(
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `aabbs` and `values` as `count` readable items each.
        let Some(elements) = (unsafe { read_pairs("aabbs", aabbs, values, count, validate_aabb, aabb_from_ffi) })
        else {
            return 0;
        };
        TREES.insert_or_error(BvhTree3D::build(elements), "every container handle is in use")
    })
}

/// Free a `BvhTree3D<u64>` previously returned by
/// [`acacia_collections_bvh_tree3d_build`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_dispose(tree: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = TREES.remove(tree);
    })
}

/// Number of elements currently stored in the BVH. Returns `0` when `tree` is
/// not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_len(tree: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| tree.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Insert an element. Writes the stable handle to `out_handle` and returns
/// `true` on success, `false` when `tree` is not live. Triggers a BVH
/// rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_insert(
    tree: u64,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: Out<'_, FfiBvhHandle>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                if out_handle.is_null() {
                    report("out_handle", ArgError::Null { len: None });
                    return false;
                }
                if !validate_aabb(aabb) {
                    return false;
                }
                let handle = tree.insert(aabb_from_ffi(aabb), value);
                out_handle.write(bvh_handle_to_ffi(handle));
                true
            })
            .unwrap_or(false)
    })
}

/// Insert `count` (aabb, value) pairs given as parallel arrays, then rebuild
/// the BVH once. Returns `true` on success. Returns `false` and inserts
/// nothing when `tree` is not live, and with the last error set when `count`
/// is negative, an input is null or misaligned while `count > 0`, or an AABB
/// is invalid.
///
/// # Safety
///
/// `aabbs` is null or points to `count` readable `FfiAabb3D` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_insert_batch(
    tree: u64,
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                // SAFETY: C# passes `aabbs` and `values` as `count` readable items each.
                let Some(elements) =
                    (unsafe { read_pairs("aabbs", aabbs, values, count, validate_aabb, aabb_from_ffi) })
                else {
                    return false;
                };
                tree.insert_batch(elements);
                true
            })
            .unwrap_or(false)
    })
}

/// Remove the element identified by `handle`. Returns `true` if an element
/// was removed; writes the removed value to `out_value` when true. Returns
/// `false` when `tree` is not live. Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_remove(
    tree: u64,
    handle: FfiBvhHandle,
    out_value: Out<'_, u64>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                if out_value.is_null() {
                    report("out_value", ArgError::Null { len: None });
                    return false;
                }
                match tree.remove(bvh_handle_from_ffi(handle)) {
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
/// last error set) or a `tree` that is not live, which change nothing.
/// Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_update(tree: u64, handle: FfiBvhHandle, new_aabb: FfiAabb3D) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                validate_aabb(new_aabb) && tree.update(bvh_handle_from_ffi(handle), aabb_from_ffi(new_aabb))
            })
            .unwrap_or(false)
    })
}

/// Remove all elements from the BVH. No-op when `tree` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_clear(tree: u64) {
    acacia_ffi_abi::guard(|| {
        TREES.with_mut(tree, BvhTree3D::clear);
    })
}

/// Rebuild the BVH from its current live element set. No-op when `tree` is
/// not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_rebuild(tree: u64) {
    acacia_ffi_abi::guard(|| {
        TREES.with_mut(tree, BvhTree3D::rebuild);
    })
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `tree` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or `query` is invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_query_aabb(
    tree: u64,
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
        TREES
            .with_mut(tree, |tree| {
                if !validate_aabb(query) {
                    return 0;
                }
                fill(out, tree.query_aabb(aabb_from_ffi(query)).copied())
            })
            .unwrap_or(0)
    })
}

/// Find all elements whose AABBs overlap a sphere. Writes up to `buf_len`
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `tree` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or the sphere is invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_query_sphere(
    tree: u64,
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
        TREES
            .with_mut(tree, |tree| {
                if !vec3_is_finite(center) {
                    set_last_error("sphere center must contain only finite values");
                    return 0;
                }
                if !validate_non_negative_radius(radius) {
                    return 0;
                }
                fill(out, tree.query_sphere(center, radius).copied())
            })
            .unwrap_or(0)
    })
}

/// Cast a ray through the BVH. Writes up to `buf_len` hits to `out_buf`,
/// ordered by ascending entry distance, and returns the total hit count,
/// which exceeds `buf_len` when some did not fit. Returns `0` when `tree` is
/// not live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or the ray is
/// invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiRayHit` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_raycast_all(
    tree: u64,
    origin: Vector3,
    direction: Vector3,
    max_distance: f32,
    out_buf: *mut FfiRayHit,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable hits.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        TREES
            .with_mut(tree, |tree| {
                if !validate_ray_3d(origin, direction, max_distance) {
                    return 0;
                }
                fill(
                    out,
                    tree.raycast_all(origin, direction, max_distance).map(ray_hit_to_ffi),
                )
            })
            .unwrap_or(0)
    })
}

/// Cast a ray through the BVH and write the first element it hits, the one
/// whose AABB it enters soonest, to `out_hit`. Returns `true` when it hits
/// one; `false` when it hits nothing or `tree` is not live, and `false` with
/// the last error set when `out_hit` is null or the ray is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_raycast(
    tree: u64,
    origin: Vector3,
    direction: Vector3,
    max_distance: f32,
    out_hit: Out<'_, FfiRayHit>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                if out_hit.is_null() {
                    report("out_hit", ArgError::Null { len: None });
                    return false;
                }
                if !validate_ray_3d(origin, direction, max_distance) {
                    return false;
                }
                match tree.raycast(origin, direction, max_distance) {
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

/// Find all elements whose AABBs contain `point`. Writes up to `buf_len`
/// values to `out_buf` and returns the total match count, which exceeds
/// `buf_len` when some did not fit. Returns `0` when `tree` is not live, and
/// `0` with the last error set when `buf_len` is negative, `out_buf` is null
/// or misaligned while `buf_len > 0`, or `point` is not finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_query_point(
    tree: u64,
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
        TREES
            .with_mut(tree, |tree| {
                if !vec3_is_finite(point) {
                    set_last_error("point must contain only finite values");
                    return 0;
                }
                fill(out, tree.query_point(point).copied())
            })
            .unwrap_or(0)
    })
}

/// Write the element whose AABB comes closest to `point` to `out_result`,
/// with the closest point of that AABB and its squared distance. Returns
/// `true` when the tree holds an element; `false` when it is empty or `tree`
/// is not live, and `false` with the last error set when `out_result` is
/// null or `point` is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_nearest(
    tree: u64,
    point: Vector3,
    out_result: Out<'_, FfiNearestResult3D>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                if out_result.is_null() {
                    report("out_result", ArgError::Null { len: None });
                    return false;
                }
                if !vec3_is_finite(point) {
                    set_last_error("point must contain only finite values");
                    return false;
                }
                match tree.nearest(point) {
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

// ---------------------------------------------------------------------------
// BvhTree2D
// ---------------------------------------------------------------------------

/// Build a `BvhTree2D<u64>` from `count` (rect, value) pairs given as
/// parallel arrays. Returns its handle; dispose with
/// [`acacia_collections_bvh_tree2d_dispose`]. Returns `0` when `count` is
/// negative, an input is null or misaligned while `count > 0`, or a rectangle
/// is invalid; the last error says which.
///
/// # Safety
///
/// `rects` is null or points to `count` readable `FfiRect` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree2d_build(
    rects: *const FfiRect,
    values: *const u64,
    count: i32,
) -> u64 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `rects` and `values` as `count` readable items each.
        let Some(elements) = (unsafe { read_pairs("rects", rects, values, count, validate_rect, rect_from_ffi) })
        else {
            return 0;
        };
        TREES_2D.insert_or_error(BvhTree2D::build(elements), "every container handle is in use")
    })
}

/// Free a `BvhTree2D<u64>` previously returned by
/// [`acacia_collections_bvh_tree2d_build`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_dispose(tree: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = TREES_2D.remove(tree);
    })
}

/// Number of elements currently stored in the BVH. Returns `0` when `tree` is
/// not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_len(tree: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| tree.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Insert an element. Writes the stable handle to `out_handle` and returns
/// `true` on success, `false` when `tree` is not live. Triggers a BVH
/// rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_insert(
    tree: u64,
    rect: FfiRect,
    value: u64,
    out_handle: Out<'_, FfiBvhHandle>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                if out_handle.is_null() {
                    report("out_handle", ArgError::Null { len: None });
                    return false;
                }
                if !validate_rect(rect) {
                    return false;
                }
                let handle = tree.insert(rect_from_ffi(rect), value);
                out_handle.write(bvh_handle_to_ffi(handle));
                true
            })
            .unwrap_or(false)
    })
}

/// Insert `count` (rect, value) pairs given as parallel arrays, then rebuild
/// the BVH once. Returns `true` on success. Returns `false` and inserts
/// nothing when `tree` is not live, and with the last error set when `count`
/// is negative, an input is null or misaligned while `count > 0`, or a
/// rectangle is invalid.
///
/// # Safety
///
/// `rects` is null or points to `count` readable `FfiRect` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree2d_insert_batch(
    tree: u64,
    rects: *const FfiRect,
    values: *const u64,
    count: i32,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                // SAFETY: C# passes `rects` and `values` as `count` readable items each.
                let Some(elements) =
                    (unsafe { read_pairs("rects", rects, values, count, validate_rect, rect_from_ffi) })
                else {
                    return false;
                };
                tree.insert_batch(elements);
                true
            })
            .unwrap_or(false)
    })
}

/// Remove the element identified by `handle`. Returns `true` if an element
/// was removed; writes the removed value to `out_value` when true. Returns
/// `false` when `tree` is not live. Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_remove(
    tree: u64,
    handle: FfiBvhHandle,
    out_value: Out<'_, u64>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                if out_value.is_null() {
                    report("out_value", ArgError::Null { len: None });
                    return false;
                }
                match tree.remove(bvh_handle_from_ffi(handle)) {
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
/// last error set) or a `tree` that is not live, which change nothing.
/// Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_update(tree: u64, handle: FfiBvhHandle, new_rect: FfiRect) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                validate_rect(new_rect) && tree.update(bvh_handle_from_ffi(handle), rect_from_ffi(new_rect))
            })
            .unwrap_or(false)
    })
}

/// Remove all elements from the BVH. No-op when `tree` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_clear(tree: u64) {
    acacia_ffi_abi::guard(|| {
        TREES_2D.with_mut(tree, BvhTree2D::clear);
    })
}

/// Rebuild the BVH from its current live element set. No-op when `tree` is
/// not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_rebuild(tree: u64) {
    acacia_ffi_abi::guard(|| {
        TREES_2D.with_mut(tree, BvhTree2D::rebuild);
    })
}

/// Find all elements whose rectangles overlap `query`. Writes up to
/// `buf_len` values to `out_buf` and returns the total match count, which
/// exceeds `buf_len` when some did not fit. Returns `0` when `tree` is not
/// live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or `query` is
/// invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree2d_query_rect(
    tree: u64,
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
        TREES_2D
            .with_mut(tree, |tree| {
                if !validate_rect(query) {
                    return 0;
                }
                fill(out, tree.query_rect(rect_from_ffi(query)).copied())
            })
            .unwrap_or(0)
    })
}

/// Find all elements whose rectangles overlap a circle. Writes up to
/// `buf_len` values to `out_buf` and returns the total match count, which
/// exceeds `buf_len` when some did not fit. Returns `0` when `tree` is not
/// live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or the circle is
/// invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree2d_query_circle(
    tree: u64,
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
        TREES_2D
            .with_mut(tree, |tree| {
                if !vec2_is_finite(center) {
                    set_last_error("circle center must contain only finite values");
                    return 0;
                }
                if !validate_non_negative_radius(radius) {
                    return 0;
                }
                fill(out, tree.query_circle(center, radius).copied())
            })
            .unwrap_or(0)
    })
}

/// Cast a ray through the BVH. Writes up to `buf_len` hits to `out_buf`,
/// ordered by ascending entry distance, and returns the total hit count,
/// which exceeds `buf_len` when some did not fit. Returns `0` when `tree` is
/// not live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or the ray is
/// invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiRayHit` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree2d_raycast_all(
    tree: u64,
    origin: Vector2,
    direction: Vector2,
    max_distance: f32,
    out_buf: *mut FfiRayHit,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable hits.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        TREES_2D
            .with_mut(tree, |tree| {
                if !validate_ray_2d(origin, direction, max_distance) {
                    return 0;
                }
                fill(
                    out,
                    tree.raycast_all(origin, direction, max_distance).map(ray_hit_to_ffi),
                )
            })
            .unwrap_or(0)
    })
}

/// Cast a ray through the BVH and write the first element it hits, the one
/// whose rectangle it enters soonest, to `out_hit`. Returns `true` when it
/// hits one; `false` when it hits nothing or `tree` is not live, and `false`
/// with the last error set when `out_hit` is null or the ray is invalid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_raycast(
    tree: u64,
    origin: Vector2,
    direction: Vector2,
    max_distance: f32,
    out_hit: Out<'_, FfiRayHit>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                if out_hit.is_null() {
                    report("out_hit", ArgError::Null { len: None });
                    return false;
                }
                if !validate_ray_2d(origin, direction, max_distance) {
                    return false;
                }
                match tree.raycast(origin, direction, max_distance) {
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

/// Find all elements whose rectangles contain `point`. Writes up to
/// `buf_len` values to `out_buf` and returns the total match count, which
/// exceeds `buf_len` when some did not fit. Returns `0` when `tree` is not
/// live, and `0` with the last error set when `buf_len` is negative,
/// `out_buf` is null or misaligned while `buf_len > 0`, or `point` is not
/// finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree2d_query_point(
    tree: u64,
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
        TREES_2D
            .with_mut(tree, |tree| {
                if !vec2_is_finite(point) {
                    set_last_error("point must contain only finite values");
                    return 0;
                }
                fill(out, tree.query_point(point).copied())
            })
            .unwrap_or(0)
    })
}

/// Write the element whose rectangle comes closest to `point` to
/// `out_result`, with the closest point of that rectangle and its squared
/// distance. Returns `true` when the tree holds an element; `false` when it
/// is empty or `tree` is not live, and `false` with the last error set when
/// `out_result` is null or `point` is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree2d_nearest(
    tree: u64,
    point: Vector2,
    out_result: Out<'_, FfiNearestResult2D>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                if out_result.is_null() {
                    report("out_result", ArgError::Null { len: None });
                    return false;
                }
                if !vec2_is_finite(point) {
                    set_last_error("point must contain only finite values");
                    return false;
                }
                match tree.nearest(point) {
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

#[cfg(test)]
#[path = "tests/bvh_tree/mod.rs"]
mod tests;
