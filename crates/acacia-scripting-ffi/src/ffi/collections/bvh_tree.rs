use std::ffi::c_void;

use acacia_collections::{BvhHandle, BvhTree};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiAabb3D, FfiBvhHandle, FfiRayHit};
use glam::Vec3;

use super::{aabb_from_ffi, validate_aabb, vec3_is_finite, vec3_is_nonzero};

fn bvh_handle_from_ffi(h: FfiBvhHandle) -> BvhHandle {
    BvhHandle::from_raw_parts(h.index, h.generation)
}

fn bvh_handle_to_ffi(h: BvhHandle) -> FfiBvhHandle {
    let (index, generation) = h.into_raw_parts();
    FfiBvhHandle { index, generation }
}

/// Build a `BvhTree<u64>` from `count` (aabb, value) pairs given as parallel
/// arrays. Returns an opaque handle; dispose with
/// [`acacia_collections_bvh_tree_dispose`]. Returns null on argument errors
/// (negative count or null input with non-zero count).
///
/// # Safety
///
/// `aabbs` must point to a readable array of at least `count` `FfiAabb3D`
/// elements; `values` must point to a readable array of at least `count`
/// `u64` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_build(
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> *mut c_void {
    unsafe {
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
    unsafe {
        if tree.is_null() {
            return;
        }
        // Safety: contract above ensures `tree` is a unique owned pointer.
        drop(Box::from_raw(tree.cast::<BvhTree<u64>>()));
    }
}

/// Number of elements currently stored in the BVH. Returns `0` when `tree` is
/// null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_len(tree: *const c_void) -> i32 {
    unsafe {
        if tree.is_null() {
            return 0;
        }
        // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
        let tree = &*tree.cast::<BvhTree<u64>>();
        tree.len().min(i32::MAX as usize) as i32
    }
}

/// Insert an element. Writes the stable handle to `out_handle` and returns
/// `true` on success. Triggers a BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_handle` must point to a
/// writable `FfiBvhHandle`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_insert(
    tree: *mut c_void,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: *mut FfiBvhHandle,
) -> bool {
    unsafe {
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
}

/// Remove the element identified by `handle`. Returns `true` if an element
/// was removed; writes the removed value to `out_value` when true. Triggers a
/// BVH rebuild.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_value` must point to a
/// writable `u64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_remove(
    tree: *mut c_void,
    handle: FfiBvhHandle,
    out_value: *mut u64,
) -> bool {
    unsafe {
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
    unsafe {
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
}

/// Remove all elements from the BVH. No-op when `tree` is null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_clear(tree: *mut c_void) {
    unsafe {
        if tree.is_null() {
            return;
        }
        // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
        let tree = &mut *tree.cast::<BvhTree<u64>>();
        tree.clear();
    }
}

/// Rebuild the BVH from its current live element set. No-op when `tree` is
/// null.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_rebuild(tree: *mut c_void) {
    unsafe {
        if tree.is_null() {
            return;
        }
        // Safety: caller guarantees `tree` is a live `BvhTree<u64>` pointer.
        let tree = &mut *tree.cast::<BvhTree<u64>>();
        tree.rebuild();
    }
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `u64` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_query_aabb(
    tree: *const c_void,
    query: FfiAabb3D,
    out_buf: *mut u64,
    buf_len: i32,
) -> i32 {
    unsafe {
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
}

/// Cast a ray through the BVH. Writes up to `buf_len` hits to `out_buf`,
/// ordered by ascending entry distance. Returns the number written.
///
/// # Safety
///
/// `tree` must point to a live `BvhTree<u64>`; `out_buf` must point to a
/// writable array of at least `buf_len` `FfiRayHit` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_raycast(
    tree: *const c_void,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    out_buf: *mut FfiRayHit,
    buf_len: i32,
) -> i32 {
    unsafe {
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
}
