use std::ffi::c_void;

use acacia_collections::KdTree;
use acacia_scripting_core::abi::{Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiNearestResult, report};
use glam::Vec3;

use super::{validate_non_negative_radius, vec3_is_finite};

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
#[unsafe(no_mangle)]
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
    let pts = if len == 0 {
        &[][..]
    } else {
        // SAFETY: caller guarantees `points` is an array of `len` elements;
        // null returned above.
        unsafe { std::slice::from_raw_parts(points, len) }
    };
    let vals = if len == 0 {
        &[][..]
    } else {
        // SAFETY: caller guarantees `values` is an array of `len` elements;
        // null returned above.
        unsafe { std::slice::from_raw_parts(values, len) }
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
            out_result.write(FfiNearestResult {
                value: *r.value,
                position: r.position,
                distance_sq: r.distance_sq,
            });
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
#[unsafe(no_mangle)]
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
    // SAFETY: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<KdTree<u64>>() };
    let cap = (k as usize).min(buf_len as usize);
    let results = tree.k_nearest(query, cap);
    // SAFETY: caller guarantees `out_buf` has at least `buf_len` writable
    // `FfiNearestResult` elements; `cap <= buf_len`.
    let slice = unsafe { std::slice::from_raw_parts_mut(out_buf, buf_len as usize) };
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
#[unsafe(no_mangle)]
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
    // SAFETY: caller guarantees `tree` is a live `KdTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<KdTree<u64>>() };
    // SAFETY: caller guarantees `out_buf` has at least `buf_len` writable
    // `FfiNearestResult` elements.
    let slice = unsafe { std::slice::from_raw_parts_mut(out_buf, buf_len as usize) };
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
