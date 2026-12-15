use crate::ffi_types::FfiAabb3D;
use crate::ffi_types::FfiBvhHandle;
use crate::ffi_types::FfiRayHit;
use acacia_collections::{BvhHandle, BvhTree};
use acacia_scripting_core::abi::SyncHandleTable;
use acacia_scripting_core::abi::{ArgError, Out, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use glam::Vec3;

use super::{aabb_from_ffi, fill, validate_aabb, vec3_is_finite, vec3_is_nonzero};

static TREES: SyncHandleTable<BvhTree<u64>> = SyncHandleTable::new();

fn bvh_handle_from_ffi(h: FfiBvhHandle) -> BvhHandle {
    BvhHandle::from_raw_parts(h.index, h.generation)
}

fn bvh_handle_to_ffi(h: BvhHandle) -> FfiBvhHandle {
    let (index, generation) = h.into_raw_parts();
    FfiBvhHandle { index, generation }
}

/// Build a `BvhTree<u64>` from `count` (aabb, value) pairs given as parallel
/// arrays. Returns its handle; dispose with
/// [`acacia_collections_bvh_tree_dispose`]. Returns `0` when `count` is
/// negative, an input is null or misaligned while `count > 0`, or an AABB is
/// invalid; the last error says which.
///
/// # Safety
///
/// `aabbs` is null or points to `count` readable `FfiAabb3D` values, and
/// `values` is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_build(
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `aabbs` as `count` readable boxes.
        let aabbs = match unsafe { slice(aabbs, count) } {
            Ok(aabbs) => aabbs,
            Err(err) => {
                report("aabbs", err);
                return 0;
            }
        };
        // SAFETY: C# passes `values` as `count` readable values.
        let values = match unsafe { slice(values, count) } {
            Ok(values) => values,
            Err(err) => {
                report("values", err);
                return 0;
            }
        };
        if aabbs.iter().any(|a| !validate_aabb(*a)) {
            return 0;
        }
        let iter = aabbs.iter().zip(values.iter()).map(|(a, v)| (aabb_from_ffi(*a), *v));
        TREES.insert_or_error(BvhTree::build(iter), "every container handle is in use")
    })
}

/// Free a `BvhTree<u64>` previously returned by
/// [`acacia_collections_bvh_tree_build`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree_dispose(tree: u64) {
    acacia_scripting_core::abi::guard(|| {
        let _ = TREES.remove(tree);
    })
}

/// Number of elements currently stored in the BVH. Returns `0` when `tree` is
/// not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree_len(tree: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| {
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
pub extern "C" fn acacia_collections_bvh_tree_insert(
    tree: u64,
    aabb: FfiAabb3D,
    value: u64,
    out_handle: Out<'_, FfiBvhHandle>,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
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

/// Remove the element identified by `handle`. Returns `true` if an element
/// was removed; writes the removed value to `out_value` when true. Returns
/// `false` when `tree` is not live. Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree_remove(tree: u64, handle: FfiBvhHandle, out_value: Out<'_, u64>) -> bool {
    acacia_scripting_core::abi::guard(|| {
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

/// Update the AABB of an existing element. No-op for stale element handles
/// or a `tree` that is not live. Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree_update(tree: u64, handle: FfiBvhHandle, new_aabb: FfiAabb3D) {
    acacia_scripting_core::abi::guard(|| {
        TREES.with_mut(tree, |tree| {
            if validate_aabb(new_aabb) {
                tree.update(bvh_handle_from_ffi(handle), aabb_from_ffi(new_aabb));
            }
        });
    })
}

/// Remove all elements from the BVH. No-op when `tree` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree_clear(tree: u64) {
    acacia_scripting_core::abi::guard(|| {
        TREES.with_mut(tree, BvhTree::clear);
    })
}

/// Rebuild the BVH from its current live element set. No-op when `tree` is
/// not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree_rebuild(tree: u64) {
    acacia_scripting_core::abi::guard(|| {
        TREES.with_mut(tree, BvhTree::rebuild);
    })
}

/// Find all elements whose AABBs overlap `query`. Writes up to `buf_len`
/// values to `out_buf`; returns the number written. Returns `0` when `tree`
/// is not live or the buffer is empty, and `0` with the last error set when
/// `buf_len` is negative or `out_buf` is null or misaligned while
/// `buf_len > 0`.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `u64` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_query_aabb(
    tree: u64,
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

/// Cast a ray through the BVH. Writes up to `buf_len` hits to `out_buf`,
/// ordered by ascending entry distance. Returns the number written. Returns
/// `0` when `tree` is not live or the buffer is empty, and `0` with the last
/// error set when `buf_len` is negative or `out_buf` is null or misaligned
/// while `buf_len > 0`.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiRayHit` slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_bvh_tree_raycast(
    tree: u64,
    origin: Vec3,
    direction: Vec3,
    max_distance: f32,
    out_buf: *mut FfiRayHit,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable hits.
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
        TREES
            .with_mut(tree, |tree| {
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
                let hits = tree.raycast(origin, direction, max_distance);
                fill(
                    out,
                    hits.map(|h| FfiRayHit {
                        value: *h.value,
                        distance: h.distance,
                    }),
                )
            })
            .unwrap_or(0)
    })
}
