use crate::ffi_types::FfiAabb3D;
use crate::ffi_types::FfiBvhHandle;
use crate::ffi_types::FfiRayHit;
use acacia_collections::{BvhHandle, BvhTree3D};
use acacia_ffi_abi::SyncHandleTable;
use acacia_ffi_abi::{ArgError, Out, out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use glam::Vec3;

use super::{
    aabb_from_ffi, fill, read_pairs, validate_aabb, validate_non_negative_radius, vec3_is_finite, vec3_is_nonzero,
};

static TREES: SyncHandleTable<BvhTree3D<u64>> = SyncHandleTable::new();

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

/// Update the AABB of an existing element. No-op for stale element handles
/// or a `tree` that is not live. Triggers a BVH rebuild.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_bvh_tree3d_update(tree: u64, handle: FfiBvhHandle, new_aabb: FfiAabb3D) {
    acacia_ffi_abi::guard(|| {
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
    center: Vec3,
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
pub unsafe extern "C" fn acacia_collections_bvh_tree3d_raycast(
    tree: u64,
    origin: Vec3,
    direction: Vec3,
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
