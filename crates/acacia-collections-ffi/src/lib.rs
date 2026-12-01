//! FFI wrappers for the spatial container types in `acacia-collections`.
//!
//! Each spatial type (`SpatialMap`, `KdTree`, `BvhTree`) is handed to C# as a
//! generational `u64` handle. The C# side owns the lifetime via the
//! `*_dispose` calls; a container leaks until it is disposed. A handle that
//! is not live (`0`, disposed, or never issued) finds nothing: every call
//! treats it as an empty answer, so it returns `0` or `false`, or does
//! nothing.
//!
//! All container methods specialize `T = u64` here. The C# side marshals
//! generic `T: unmanaged` by reinterpreting the caller-owned buffers as
//! contiguous `u64` slots; that work lives in the managed wrapper.

use std::mem::MaybeUninit;

use crate::ffi_types::FfiAabb3D;
use acacia_core::Aabb3D;
use acacia_scripting_core::abi::write_iter;
use acacia_scripting_core::error_buffer::set_last_error;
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

pub(crate) fn validate_non_negative_radius(radius: f32) -> bool {
    if !radius.is_finite() || radius < 0.0 {
        set_last_error("radius must be finite and non-negative");
        return false;
    }
    true
}

/// Writes `items` into the front of `out` until either runs out and returns
/// how many it wrote.
pub(crate) fn fill<T>(out: &mut [MaybeUninit<T>], items: impl IntoIterator<Item = T>) -> i32 {
    write_iter(out, items).min(i32::MAX as usize) as i32
}

mod spatial_map;
pub use spatial_map::{
    acacia_collections_spatial_map_clear, acacia_collections_spatial_map_dispose,
    acacia_collections_spatial_map_insert, acacia_collections_spatial_map_len, acacia_collections_spatial_map_new,
    acacia_collections_spatial_map_query_aabb, acacia_collections_spatial_map_query_sphere,
    acacia_collections_spatial_map_rebuild, acacia_collections_spatial_map_remove,
    acacia_collections_spatial_map_update,
};

mod kd_tree;
pub use kd_tree::{
    acacia_collections_kd_tree_build, acacia_collections_kd_tree_dispose, acacia_collections_kd_tree_k_nearest,
    acacia_collections_kd_tree_len, acacia_collections_kd_tree_nearest, acacia_collections_kd_tree_within_radius,
};

mod bvh_tree;
pub use bvh_tree::{
    acacia_collections_bvh_tree_build, acacia_collections_bvh_tree_clear, acacia_collections_bvh_tree_dispose,
    acacia_collections_bvh_tree_insert, acacia_collections_bvh_tree_len, acacia_collections_bvh_tree_query_aabb,
    acacia_collections_bvh_tree_raycast, acacia_collections_bvh_tree_rebuild, acacia_collections_bvh_tree_remove,
    acacia_collections_bvh_tree_update,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-collections-ffi",
    exports: [
        acacia_collections_spatial_map_new,
        acacia_collections_spatial_map_dispose,
        acacia_collections_spatial_map_insert,
        acacia_collections_spatial_map_remove,
        acacia_collections_spatial_map_update,
        acacia_collections_spatial_map_clear,
        acacia_collections_spatial_map_rebuild,
        acacia_collections_spatial_map_len,
        acacia_collections_spatial_map_query_aabb,
        acacia_collections_spatial_map_query_sphere,
        acacia_collections_kd_tree_build,
        acacia_collections_kd_tree_dispose,
        acacia_collections_kd_tree_len,
        acacia_collections_kd_tree_nearest,
        acacia_collections_kd_tree_k_nearest,
        acacia_collections_kd_tree_within_radius,
        acacia_collections_bvh_tree_build,
        acacia_collections_bvh_tree_dispose,
        acacia_collections_bvh_tree_len,
        acacia_collections_bvh_tree_insert,
        acacia_collections_bvh_tree_remove,
        acacia_collections_bvh_tree_update,
        acacia_collections_bvh_tree_clear,
        acacia_collections_bvh_tree_rebuild,
        acacia_collections_bvh_tree_query_aabb,
        acacia_collections_bvh_tree_raycast,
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
