use std::ffi::c_void;

use acacia_collections::{BvhHandle, BvhTree};
use acacia_scripting_core::abi::{Out, out_slice, required, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiAabb3D, FfiBvhHandle, FfiRayHit, report};
use glam::Vec3;

use super::{aabb_from_ffi, fill, validate_aabb, vec3_is_finite, vec3_is_nonzero};

fn bvh_handle_from_ffi(h: FfiBvhHandle) -> BvhHandle {
    BvhHandle::from_raw_parts(h.index, h.generation)
}

fn bvh_handle_to_ffi(h: BvhHandle) -> FfiBvhHandle {
    let (index, generation) = h.into_raw_parts();
    FfiBvhHandle { index, generation }
}

/// Build a `BvhTree<u64>` from `count` (aabb, value) pairs given as parallel
/// arrays. Returns an opaque handle; dispose with
/// [`acacia_collections_bvh_tree_dispose`]. Returns null when `count` is
/// negative, an input is null or misaligned while `count > 0`, or an AABB is
/// invalid; the last error says which.
///
/// # Safety
///
/// `aabbs` is null or points to `count` readable `FfiAabb3D` values, and
/// `values` is null or points to `count` readable `u64` values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_build(
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> *mut c_void {
    // SAFETY: C# passes `aabbs` as `count` readable boxes.
    let aabbs = match unsafe { slice(aabbs, count) } {
        Ok(aabbs) => aabbs,
        Err(err) => {
            report("aabbs", err);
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
    if aabbs.iter().any(|a| !validate_aabb(*a)) {
        return std::ptr::null_mut();
    }
    let iter = aabbs
        .iter()
        .zip(values.iter())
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_dispose(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // SAFETY: contract above ensures `tree` is a unique owned pointer.
    drop(unsafe { Box::from_raw(tree.cast::<BvhTree<u64>>()) });
}

/// Number of elements currently stored in the BVH. Returns `0` when `tree` is
/// null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_len(tree: *const c_void) -> i32 {
    if tree.is_null() {
        return 0;
    }
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<BvhTree<u64>>() };
    tree.len().min(i32::MAX as usize) as i32
}

/// Insert an element. Writes the stable handle to `out_handle` and returns
/// `true` on success. Triggers a BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_insert(
    tree: *mut c_void,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: Out<'_, FfiBvhHandle>,
) -> bool {
    if tree.is_null() {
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
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &mut *tree.cast::<BvhTree<u64>>() };
    let handle = tree.insert(aabb_from_ffi(aabb), value);
    out_handle.write(bvh_handle_to_ffi(handle));
    true
}

/// Remove the element identified by `handle`. Returns `true` if an element
/// was removed; writes the removed value to `out_value` when true. Triggers a
/// BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_remove(
    tree: *mut c_void,
    handle: FfiBvhHandle,
    out_value: Out<'_, u64>,
) -> bool {
    if tree.is_null() {
        return false;
    }
    let out_value = match required(out_value) {
        Ok(out) => out,
        Err(err) => {
            report("out_value", err);
            return false;
        }
    };
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &mut *tree.cast::<BvhTree<u64>>() };
    match tree.remove(bvh_handle_from_ffi(handle)) {
        Some(value) => {
            out_value.write(value);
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_update(
    tree: *mut c_void,
    handle: FfiBvhHandle,
    new_aabb: FfiAabb3D,
) {
    if tree.is_null() {
        return;
    }
    if !validate_aabb(new_aabb) {
        return;
    }
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &mut *tree.cast::<BvhTree<u64>>() };
    tree.update(bvh_handle_from_ffi(handle), aabb_from_ffi(new_aabb));
}

/// Remove all elements from the BVH. No-op when `tree` is null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_clear(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &mut *tree.cast::<BvhTree<u64>>() };
    tree.clear();
}

/// Rebuild the BVH from its current live element set. No-op when `tree` is
/// null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_rebuild(tree: *mut c_void) {
    if tree.is_null() {
        return;
    }
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &mut *tree.cast::<BvhTree<u64>>() };
    tree.rebuild();
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` on a null
/// `tree` or an empty buffer, and `0` with the last error set when `buf_len`
/// is negative or `out_buf` is null or misaligned while `buf_len > 0`.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_buf` is null or points to
/// `buf_len` writable `u64` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_query_aabb(
    tree: *const c_void,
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
    if tree.is_null() || out.is_empty() {
        return 0;
    }
    if !validate_aabb(query) {
        return 0;
    }
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<BvhTree<u64>>() };
    fill(out, tree.query_aabb(aabb_from_ffi(query)).copied())
}

/// Cast a ray through the BVH. Writes up to `buf_len` hits to `out_buf`,
/// ordered by ascending entry distance. Returns the number written. Returns
/// `0` on a null `tree` or an empty buffer, and `0` with the last error set
/// when `buf_len` is negative or `out_buf` is null or misaligned while
/// `buf_len > 0`.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_buf` is null or points to
/// `buf_len` writable `FfiRayHit` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_raycast(
    tree: *const c_void,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    out_buf: *mut FfiRayHit,
    buf_len: i32,
) -> i32 {
    // SAFETY: C# passes `out_buf` as `buf_len` writable hits.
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
    // SAFETY: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
    let tree = unsafe { &*tree.cast::<BvhTree<u64>>() };
    let hits = tree.raycast(origin, direction, max_distance);
    fill(
        out,
        hits.map(|h| FfiRayHit {
            value: *h.value,
            distance: h.distance,
        }),
    )
}
