use crate::ffi_types::{FfiNearestResult2D, FfiNearestResult3D};
use acacia_collections::{KdTree2D, KdTree3D, NearestResult2D, NearestResult3D};
use acacia_ffi_abi::SyncHandleTable;
use acacia_ffi_abi::{ArgError, Out, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use glam::{Vec2, Vec3};

use super::{fill, validate_non_negative_radius, vec2_is_finite, vec3_is_finite};

static TREES: SyncHandleTable<KdTree3D<u64>> = SyncHandleTable::new();
static TREES_2D: SyncHandleTable<KdTree2D<u64>> = SyncHandleTable::new();

fn nearest_2d_to_ffi(r: NearestResult2D<'_, u64>) -> FfiNearestResult2D {
    FfiNearestResult2D {
        value: *r.value,
        position: r.position,
        distance_sq: r.distance_sq,
    }
}

fn nearest_to_ffi(r: NearestResult3D<'_, u64>) -> FfiNearestResult3D {
    FfiNearestResult3D {
        value: *r.value,
        position: r.position,
        distance_sq: r.distance_sq,
    }
}

/// Build a `KdTree3D<u64>` from `count` (point, value) pairs given as parallel
/// arrays. Returns its handle; dispose with
/// [`acacia_collections_kd_tree3d_dispose`]. Returns `0` when `count` is
/// negative, an input is null or misaligned while `count > 0`, or a point is
/// not finite; the last error says which.
///
/// # Safety
///
/// `points` is null or points to `count` readable `Vec3` values, and `values`
/// is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree3d_build(
    points: *const Vec3,
    values: *const u64,
    count: i32,
) -> u64 {
    acacia_ffi_abi::guard(|| {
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
        TREES.insert_or_error(KdTree3D::build(iter), "every container handle is in use")
    })
}

/// Free a `KdTree3D<u64>` previously returned by
/// [`acacia_collections_kd_tree3d_build`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree3d_dispose(tree: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = TREES.remove(tree);
    })
}

/// Number of points stored in the tree. Returns `0` when `tree` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree3d_len(tree: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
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
pub extern "C" fn acacia_collections_kd_tree3d_nearest(
    tree: u64,
    query: Vec3,
    out_result: Out<'_, FfiNearestResult3D>,
) -> bool {
    acacia_ffi_abi::guard(|| {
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
/// distance. Writes up to `buf_len` of them to `out_buf` and returns how many
/// there are, `min(k, len)`, which exceeds `buf_len` when some did not fit.
/// Returns `0` when `tree` is not live, and `0` with the last error set when
/// `buf_len` or `k` is negative, `out_buf` is null or misaligned while
/// `buf_len > 0`, or `query` is not finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiNearestResult3D`
/// slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree3d_k_nearest(
    tree: u64,
    query: Vec3,
    k: i32,
    out_buf: *mut FfiNearestResult3D,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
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
        TREES
            .with_mut(tree, |tree| {
                if !vec3_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return 0;
                }
                fill(out, tree.k_nearest(query, k as usize).map(nearest_to_ffi))
            })
            .unwrap_or(0)
    })
}

/// Find all points within `radius` of `query`. Writes up to `buf_len` results
/// to `out_buf` and returns the total match count, which exceeds `buf_len`
/// when some did not fit. Returns `0` when `tree` is not live, and `0` with
/// the last error set when `buf_len` is negative, `out_buf` is null or
/// misaligned while `buf_len > 0`, or the query or radius is invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiNearestResult3D`
/// slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree3d_within_radius(
    tree: u64,
    query: Vec3,
    radius: f32,
    out_buf: *mut FfiNearestResult3D,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable results.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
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

/// Build a `KdTree2D<u64>` from `count` (point, value) pairs given as parallel
/// arrays. Returns its handle; dispose with
/// [`acacia_collections_kd_tree2d_dispose`]. Returns `0` when `count` is
/// negative, an input is null or misaligned while `count > 0`, or a point is
/// not finite; the last error says which.
///
/// # Safety
///
/// `points` is null or points to `count` readable `Vec2` values, and `values`
/// is null or points to `count` readable `u64` values.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree2d_build(
    points: *const Vec2,
    values: *const u64,
    count: i32,
) -> u64 {
    acacia_ffi_abi::guard(|| {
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
        if points.iter().any(|p| !vec2_is_finite(*p)) {
            set_last_error("kd-tree points must contain only finite values");
            return 0;
        }
        let iter = points.iter().copied().zip(values.iter().copied());
        TREES_2D.insert_or_error(KdTree2D::build(iter), "every container handle is in use")
    })
}

/// Free a `KdTree2D<u64>` previously returned by
/// [`acacia_collections_kd_tree2d_build`]. A handle that is not live, `0`
/// included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree2d_dispose(tree: u64) {
    acacia_ffi_abi::guard(|| {
        let _ = TREES_2D.remove(tree);
    })
}

/// Number of points stored in the tree. Returns `0` when `tree` is not live.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree2d_len(tree: u64) -> i32 {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| tree.len().min(i32::MAX as usize) as i32)
            .unwrap_or(0)
    })
}

/// Find the nearest point to `query`. Returns `true` if a result was written
/// to `out_result`; `false` if `tree` is not live, `out_result` is null or
/// the tree is empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_collections_kd_tree2d_nearest(
    tree: u64,
    query: Vec2,
    out_result: Out<'_, FfiNearestResult2D>,
) -> bool {
    acacia_ffi_abi::guard(|| {
        TREES_2D
            .with_mut(tree, |tree| {
                if out_result.is_null() {
                    report("out_result", ArgError::Null { len: None });
                    return false;
                }
                if !vec2_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return false;
                }
                match tree.nearest(query) {
                    Some(r) => {
                        out_result.write(nearest_2d_to_ffi(r));
                        true
                    }
                    None => false,
                }
            })
            .unwrap_or(false)
    })
}

/// Find the `k` nearest points to `query`, ordered by ascending squared
/// distance. Writes up to `buf_len` of them to `out_buf` and returns how many
/// there are, `min(k, len)`, which exceeds `buf_len` when some did not fit.
/// Returns `0` when `tree` is not live, and `0` with the last error set when
/// `buf_len` or `k` is negative, `out_buf` is null or misaligned while
/// `buf_len > 0`, or `query` is not finite.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiNearestResult2D`
/// slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree2d_k_nearest(
    tree: u64,
    query: Vec2,
    k: i32,
    out_buf: *mut FfiNearestResult2D,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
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
        TREES_2D
            .with_mut(tree, |tree| {
                if !vec2_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return 0;
                }
                fill(out, tree.k_nearest(query, k as usize).map(nearest_2d_to_ffi))
            })
            .unwrap_or(0)
    })
}

/// Find all points within `radius` of `query`. Writes up to `buf_len` results
/// to `out_buf` and returns the total match count, which exceeds `buf_len`
/// when some did not fit. Returns `0` when `tree` is not live, and `0` with
/// the last error set when `buf_len` is negative, `out_buf` is null or
/// misaligned while `buf_len > 0`, or the query or radius is invalid.
///
/// # Safety
///
/// `out_buf` is null or points to `buf_len` writable `FfiNearestResult2D`
/// slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_collections_kd_tree2d_within_radius(
    tree: u64,
    query: Vec2,
    radius: f32,
    out_buf: *mut FfiNearestResult2D,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable results.
        let out = match unsafe { out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        TREES_2D
            .with_mut(tree, |tree| {
                if !vec2_is_finite(query) {
                    set_last_error("kd-tree query must contain only finite values");
                    return 0;
                }
                if !validate_non_negative_radius(radius) {
                    return 0;
                }
                fill(out, tree.within_radius(query, radius).map(nearest_2d_to_ffi))
            })
            .unwrap_or(0)
    })
}
