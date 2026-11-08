use std::ffi::c_void;

use acacia_collections::{KdTree, NearestResult};
use acacia_scripting_core::abi::{Out, out_slice, required, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiNearestResult, report};
use glam::Vec3;

use super::{fill, validate_non_negative_radius, vec3_is_finite};

fn nearest_to_ffi(r: NearestResult<'_, u64>) -> FfiNearestResult {
    FfiNearestResult {
        value: *r.value,
        position: r.position,
        distance_sq: r.distance_sq,
    }
}

/// Build a `KdTree<u64>` from `count` (point, value) pairs given as parallel
/// arrays. Returns an opaque handle; dispose with
/// [`acacia_collections_kd_tree_dispose`]. Returns null when `count` is
/// negative, an input is null or misaligned while `count > 0`, or a point is
/// not finite; the last error says which.
///
/// # Safety
///
/// `points` is null or points to `count` readable `Vec3` values, and `values`
/// is null or points to `count` readable `u64` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_build(
    points: *const Vec3,
    values: *const u64,
    count: i32,
) -> *mut c_void {
    // SAFETY: C# passes `points` as `count` readable points.
    let points = match unsafe { slice(points, count) } {
        Ok(points) => points,
        Err(err) => {
            report("points", err);
            return std::ptr::null_mut();
        }
    };
    // SAFETY: C# passes `values` as `count` readable values.
    let values = match unsafe { slice(values, count) } {
        Ok(values) => values,
        Err(err) => {
            report("values", err);
            return std::ptr::null_mut();
        }
    };
    if points.iter().any(|p| !vec3_is_finite(*p)) {
        set_last_error("kd-tree points must contain only finite values");
        return std::ptr::null_mut();
    }
    let iter = points.iter().copied().zip(values.iter().copied());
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_dispose(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // SAFETY: contract above ensures `tree` is a unique owned pointer.
    drop(unsafe { Box::from_raw(tree.cast::<KdTree<u64>>()) });
}

/// Number of points stored in the tree. Returns `0` when `tree` is null.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_len(tree: *const c_void) -> i32 {
    if tree.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<KdTree<u64>>() };
    tree.len().min(i32::MAX as usize) as i32
}

/// Find the nearest point to `query`. Returns `true` if a result was written
/// to `out_result`; `false` if `tree`/`out_result` is null or the tree is
/// empty.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_nearest(
    tree: *const c_void,
    query: Vec3,
    out_result: Out<'_, FfiNearestResult>,
) -> bool {
    if tree.is_null() {
        return false;
    }
    let out_result = match required(out_result) {
        Ok(out) => out,
        Err(err) => {
            report("out_result", err);
            return false;
        }
    };
    if !vec3_is_finite(query) {
        set_last_error("kd-tree query must contain only finite values");
        return false;
    }
    // SAFETY: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<KdTree<u64>>() };
    match tree.nearest(query) {
        Some(r) => {
            out_result.write(nearest_to_ffi(r));
            true
        }
        None => false,
    }
}

/// Find the `k` nearest points to `query`, ordered by ascending squared
/// distance. Writes up to `min(k, buf_len)` results to `out_buf` and returns
/// the number written. Returns `0` with the last error set when `buf_len` or
/// `k` is negative or `out_buf` is null or misaligned while `buf_len > 0`.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`; `out_buf` is null or points to
/// `buf_len` writable `FfiNearestResult` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_k_nearest(
    tree: *const c_void,
    query: Vec3,
    k: i32,
    out_buf: *mut FfiNearestResult,
    buf_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_len` writable results.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if k < 0 {
        set_last_error("k must be non-negative");
        return 0;
    }
    if tree.is_null() || out.is_empty() || k == 0 {
        return 0;
    }
    if !vec3_is_finite(query) {
        set_last_error("kd-tree query must contain only finite values");
        return 0;
    }
    // SAFETY: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<KdTree<u64>>() };
    let results = tree.k_nearest(query, (k as usize).min(out.len()));
    fill(out, results.into_iter().map(nearest_to_ffi))
}

/// Find all points within `radius` of `query`. Writes up to `buf_len` results
/// to `out_buf` and returns the number written. Returns `0` on a null `tree`
/// or an empty buffer, and `0` with the last error set when `buf_len` is
/// negative or `out_buf` is null or misaligned while `buf_len > 0`.
///
/// # Safety
///
/// `tree` must point to a live `KdTree<u64>`; `out_buf` is null or points to
/// `buf_len` writable `FfiNearestResult` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_within_radius(
    tree: *const c_void,
    query: Vec3,
    radius: f32,
    out_buf: *mut FfiNearestResult,
    buf_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_len` writable results.
    let out = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => {
            report("out_buf", err);
            return 0;
        }
    };
    if tree.is_null() || out.is_empty() {
        return 0;
    }
    if !vec3_is_finite(query) {
        set_last_error("kd-tree query must contain only finite values");
        return 0;
    }
    if !validate_non_negative_radius(radius) {
        return 0;
    }
    // SAFETY: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<KdTree<u64>>() };
    fill(out, tree.within_radius(query, radius).map(nearest_to_ffi))
}
