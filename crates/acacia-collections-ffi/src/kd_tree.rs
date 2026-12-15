use crate::ffi_types::FfiNearestResult;
use acacia_collections::{KdTree, NearestResult};
use acacia_scripting_core::abi::SyncHandleTable;
use acacia_scripting_core::abi::{ArgError, Out, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use glam::Vec3;

use super::{fill, validate_non_negative_radius, vec3_is_finite};

static TREES: SyncHandleTable<KdTree<u64>> = SyncHandleTable::new();

fn nearest_to_ffi(r: NearestResult<'_, u64>) -> FfiNearestResult {
    FfiNearestResult {
        value: *r.value,
        position: r.position,
        distance_sq: r.distance_sq,
    }
}

/// Build a `KdTree<u64>` from `count` (point, value) pairs given as parallel
/// arrays. Returns its handle; dispose with
/// [`acacia_collections_kd_tree_dispose`]. Returns `0` when `count` is
/// negative, an input is null or misaligned while `count > 0`, or a point is
/// not finite; the last error says which.
///
/// # Safety
///
/// `points` is null or points to `count` readable `Vec3` values, and `values`
/// is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_build(points: *const Vec3, values: *const u64, count: i32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `points` as `count` readable points.
        let points = match unsafe { slice(points, count) } {
            Ok(points) => points,
            Err(err) => {
                report("points", err);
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
        if points.iter().any(|p| !vec3_is_finite(*p)) {
            set_last_error("kd-tree points must contain only finite values");
            return 0;
        }
        let iter = points.iter().copied().zip(values.iter().copied());
        TREES.insert_or_error(KdTree::build(iter), "every container handle is in use")
    })
}

/// Free a `KdTree<u64>` previously returned by
/// [`acacia_collections_kd_tree_build`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree_dispose(tree: u64) {
    acacia_scripting_core::abi::guard(|| {
        let _ = TREES.remove(tree);
    })
}

/// Number of points stored in the tree. Returns `0` when `tree` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree_len(tree: u64) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        TREES
            .with_mut(tree, |tree| tree.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Find the nearest point to `query`. Returns `true` if a result was written
/// to `out_result`; `false` if `tree` is not live, `out_result` is null or
/// the tree is empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree_nearest(
    tree: u64,
    query: Vec3,
    out_result: Out<'_, FfiNearestResult>,
) -> bool {
    acacia_scripting_core::abi::guard(|| {
        TREES
            .with_mut(tree, |tree| {
                if out_result.is_null() {
                    report("out_result", ArgError::Null { len: None });
                    return false;
                }
                if !vec3_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return false;
                }
                match tree.nearest(query) {
                    Some(r) => {
                        out_result.write(nearest_to_ffi(r));
                        true
                    }
                    None => false,
                }
            })
            .unwrap_or(false)
    })
}

/// Find the `k` nearest points to `query`, ordered by ascending squared
/// distance. Writes up to `min(k, buf_len)` results to `out_buf` and returns
/// the number written. Returns `0` with the last error set when `buf_len` or
/// `k` is negative or `out_buf` is null or misaligned while `buf_len > 0`.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiNearestResult`
/// slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_k_nearest(
    tree: u64,
    query: Vec3,
    k: i32,
    out_buf: *mut FfiNearestResult,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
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
        if out.is_empty() || k == 0 {
            return 0;
        }
        TREES
            .with_mut(tree, |tree| {
                if !vec3_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return 0;
                }
                let results = tree.k_nearest(query, (k as usize).min(out.len()));
                fill(out, results.into_iter().map(nearest_to_ffi))
            })
            .unwrap_or(0)
    })
}

/// Find all points within `radius` of `query`. Writes up to `buf_len` results
/// to `out_buf` and returns the number written. Returns `0` when `tree` is
/// not live or the buffer is empty, and `0` with the last error set when
/// `buf_len` is negative or `out_buf` is null or misaligned while
/// `buf_len > 0`.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiNearestResult`
/// slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree_within_radius(
    tree: u64,
    query: Vec3,
    radius: f32,
    out_buf: *mut FfiNearestResult,
    buf_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable results.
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
                if !vec3_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return 0;
                }
                if !validate_non_negative_radius(radius) {
                    return 0;
                }
                fill(out, tree.within_radius(query, radius).map(nearest_to_ffi))
            })
            .unwrap_or(0)
    })
}
