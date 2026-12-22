//! FFI wrappers for the spatial container types in `acacia-collections`.
//!
//! Each spatial type (`SpatialMap3D`, `KdTree3D`, `BvhTree3D`) is handed to C# as a
//! generational `u64` handle. The C# side owns the lifetime via the
//! `*_dispose` calls; a container leaks until it is disposed. A handle that
//! is not live (`0`, disposed, or never issued) finds nothing: every call
//! treats it as an empty answer, so it returns `0` or `false`, or does
//! nothing.
//!
//! All container methods specialize `T = u64` here. The C# side keeps each
//! element's value in a managed side table and stores the value's id here,
//! so a C# container holds any type; that work lives in the managed wrapper.

use std::mem::MaybeUninit;

use crate::ffi_types::FfiAabb3D;
use acacia_core::Aabb3D;
use acacia_ffi_abi::{slice, write_iter};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;
use glam::Vec3;

// ---------------------------------------------------------------------------
// Small conversion helpers
// ---------------------------------------------------------------------------

pub(crate) fn aabb_from_ffi(a: FfiAabb3D) -> Aabb3D {
    Aabb3D::from_min_max(a.min, a.max)
}

pub(crate) fn vec3_is_finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

pub(crate) fn vec3_is_nonzero(v: Vec3) -> bool {
    v.x != 0.0 || v.y != 0.0 || v.z != 0.0
}

pub(crate) fn validate_aabb(a: FfiAabb3D) -> bool {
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

/// Reads `count` `(aabb, value)` pairs from parallel arrays, checking every
/// AABB before any is used so a batch is taken whole or not at all. Returns
/// `None` with the last error set when `count` is negative, an input is null
/// or misaligned while `count > 0`, or an AABB is invalid.
///
/// # Safety
///
/// `aabbs` is null or points to `count` readable `FfiAabb3D` values, and
/// `values` is null or points to `count` readable `u64` values.
pub(crate) unsafe fn read_aabb_pairs<'a>(
    aabbs: *const FfiAabb3D,
    values: *const u64,
    count: i32,
) -> Option<impl Iterator<Item = (Aabb3D, u64)> + 'a> {
    // SAFETY: the caller passes `aabbs` as `count` readable boxes.
    let aabbs: &'a [FfiAabb3D] = match unsafe { slice(aabbs, count) } {
        Ok(aabbs) => aabbs,
        Err(err) => {
            report("aabbs", err);
            return None;
        }
    };
    // SAFETY: the caller passes `values` as `count` readable values.
    let values: &'a [u64] = match unsafe { slice(values, count) } {
        Ok(values) => values,
        Err(err) => {
            report("values", err);
            return None;
        }
    };
    if !aabbs.iter().all(|a| validate_aabb(*a)) {
        return None;
    }
    Some(aabbs.iter().zip(values).map(|(a, v)| (aabb_from_ffi(*a), *v)))
}

pub(crate) fn validate_non_negative_radius(radius: f32) -> bool {
    if !radius.is_finite() || radius < 0.0 {
        set_last_error("radius must be finite and non-negative");
        return false;
    }
    true
}

/// Writes `items` into the front of `out` until it is full and returns how
/// many items there are in all, clamped to `i32::MAX`: a count above
/// `out.len()` tells the caller that some did not fit.
pub(crate) fn fill<T>(out: &mut [MaybeUninit<T>], items: impl IntoIterator<Item = T>) -> i32 {
    let mut items = items.into_iter();
    let written = write_iter(out, items.by_ref());
    written.saturating_add(items.count()).min(i32::MAX as usize) as i32
}

mod spatial_map;
pub use spatial_map::{
    acacia_collections_spatial_map3d_clear, acacia_collections_spatial_map3d_dispose,
    acacia_collections_spatial_map3d_insert, acacia_collections_spatial_map3d_insert_batch,
    acacia_collections_spatial_map3d_len, acacia_collections_spatial_map3d_new,
    acacia_collections_spatial_map3d_query_aabb, acacia_collections_spatial_map3d_query_frustum,
    acacia_collections_spatial_map3d_query_sphere, acacia_collections_spatial_map3d_rebuild,
    acacia_collections_spatial_map3d_remove, acacia_collections_spatial_map3d_update,
};

mod kd_tree;
pub use kd_tree::{
    acacia_collections_kd_tree3d_build, acacia_collections_kd_tree3d_dispose, acacia_collections_kd_tree3d_k_nearest,
    acacia_collections_kd_tree3d_len, acacia_collections_kd_tree3d_nearest, acacia_collections_kd_tree3d_within_radius,
};

mod bvh_tree;
pub use bvh_tree::{
    acacia_collections_bvh_tree3d_build, acacia_collections_bvh_tree3d_clear, acacia_collections_bvh_tree3d_dispose,
    acacia_collections_bvh_tree3d_insert, acacia_collections_bvh_tree3d_insert_batch,
    acacia_collections_bvh_tree3d_len, acacia_collections_bvh_tree3d_query_aabb,
    acacia_collections_bvh_tree3d_query_sphere, acacia_collections_bvh_tree3d_raycast,
    acacia_collections_bvh_tree3d_rebuild, acacia_collections_bvh_tree3d_remove, acacia_collections_bvh_tree3d_update,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-collections-ffi",
    exports: [
        acacia_collections_spatial_map3d_new,
        acacia_collections_spatial_map3d_dispose,
        acacia_collections_spatial_map3d_insert,
        acacia_collections_spatial_map3d_remove,
        acacia_collections_spatial_map3d_update,
        acacia_collections_spatial_map3d_clear,
        acacia_collections_spatial_map3d_rebuild,
        acacia_collections_spatial_map3d_len,
        acacia_collections_spatial_map3d_query_aabb,
        acacia_collections_spatial_map3d_query_sphere,
        acacia_collections_spatial_map3d_insert_batch,
        acacia_collections_spatial_map3d_query_frustum,
        acacia_collections_kd_tree3d_build,
        acacia_collections_kd_tree3d_dispose,
        acacia_collections_kd_tree3d_len,
        acacia_collections_kd_tree3d_nearest,
        acacia_collections_kd_tree3d_k_nearest,
        acacia_collections_kd_tree3d_within_radius,
        acacia_collections_bvh_tree3d_build,
        acacia_collections_bvh_tree3d_dispose,
        acacia_collections_bvh_tree3d_len,
        acacia_collections_bvh_tree3d_insert,
        acacia_collections_bvh_tree3d_remove,
        acacia_collections_bvh_tree3d_update,
        acacia_collections_bvh_tree3d_clear,
        acacia_collections_bvh_tree3d_rebuild,
        acacia_collections_bvh_tree3d_query_aabb,
        acacia_collections_bvh_tree3d_raycast,
        acacia_collections_bvh_tree3d_insert_batch,
        acacia_collections_bvh_tree3d_query_sphere,
    ],
}

pub fn register() {
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

pub mod ffi_types {
    use glam::Vec3;

    include!("ffi_types_collections.rs");
}
