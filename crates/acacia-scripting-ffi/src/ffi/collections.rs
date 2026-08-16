//! FFI wrappers for the spatial container types in `acacia-collections`.
//!
//! Each spatial type (`SpatialMap`, `KdTree`, `BvhTree`) is exposed as an
//! opaque `*mut c_void` handle. The C# side owns the lifetime via the
//! `*_dispose` calls; calling `*_dispose` exactly once is required to avoid
//! leaks (or to avoid double-free).
//!
//! All container methods specialize `T = u64` here. The C# side marshals
//! generic `T: unmanaged` by reinterpreting the caller-owned buffers as
//! contiguous `u64` slots; that work lives in the managed wrapper.

use acacia_collections::Aabb3D;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::FfiAabb3D;
use glam::Vec3;

// ---------------------------------------------------------------------------
// Small conversion helpers
// ---------------------------------------------------------------------------

pub(super) fn aabb_from_ffi(a: FfiAabb3D) -> Aabb3D {
    Aabb3D::from_min_max(a.min, a.max)
}

pub(super) fn vec3_is_finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

pub(super) fn vec3_is_nonzero(v: Vec3) -> bool {
    v.x != 0.0 || v.y != 0.0 || v.z != 0.0
}

pub(super) fn validate_aabb(a: FfiAabb3D) -> bool {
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

pub(super) fn validate_non_negative_radius(radius: f32) -> bool {
    if !radius.is_finite() || radius < 0.0 {
        set_last_error("radius must be finite and non-negative");
        return false;
    }
    true
}

mod spatial_map;
pub use spatial_map::{
    acacia_collections_spatial_map_clear, acacia_collections_spatial_map_dispose,
    acacia_collections_spatial_map_insert, acacia_collections_spatial_map_len,
    acacia_collections_spatial_map_new, acacia_collections_spatial_map_query_aabb,
    acacia_collections_spatial_map_query_sphere, acacia_collections_spatial_map_rebuild,
    acacia_collections_spatial_map_remove, acacia_collections_spatial_map_update,
};

mod kd_tree;
pub use kd_tree::{
    acacia_collections_kd_tree_build, acacia_collections_kd_tree_dispose,
    acacia_collections_kd_tree_k_nearest, acacia_collections_kd_tree_len,
    acacia_collections_kd_tree_nearest, acacia_collections_kd_tree_within_radius,
};

mod bvh_tree;
pub use bvh_tree::{
    acacia_collections_bvh_tree_build, acacia_collections_bvh_tree_clear,
    acacia_collections_bvh_tree_dispose, acacia_collections_bvh_tree_insert,
    acacia_collections_bvh_tree_len, acacia_collections_bvh_tree_query_aabb,
    acacia_collections_bvh_tree_raycast, acacia_collections_bvh_tree_rebuild,
    acacia_collections_bvh_tree_remove, acacia_collections_bvh_tree_update,
};

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_scripting_core::{FfiBvhHandle, FfiNearestResult, FfiRayHit, FfiSpatialHandle};

    fn ffi_aabb(min: Vec3, max: Vec3) -> FfiAabb3D {
        FfiAabb3D { min, max }
    }

    fn unit_aabb_at(center: Vec3) -> FfiAabb3D {
        ffi_aabb(center - Vec3::splat(0.5), center + Vec3::splat(0.5))
    }

    #[test]
    fn spatial_map_null_safe_ops() {
        // All ops accept null with defined behavior.
        unsafe {
            acacia_collections_spatial_map_dispose(std::ptr::null_mut());
            acacia_collections_spatial_map_clear(std::ptr::null_mut());
            acacia_collections_spatial_map_rebuild(std::ptr::null_mut());
            assert_eq!(acacia_collections_spatial_map_len(std::ptr::null()), 0);
            let mut handle = FfiSpatialHandle {
                index: 0,
                generation: 0,
            };
            assert!(!acacia_collections_spatial_map_insert(
                std::ptr::null_mut(),
                unit_aabb_at(Vec3::ZERO),
                42,
                &mut handle,
            ));
        }
    }

    #[test]
    fn kd_tree_build_empty_is_ok() {
        unsafe {
            let tree = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), 0);
            assert!(!tree.is_null(), "empty kd-tree should still allocate");
            assert_eq!(acacia_collections_kd_tree_len(tree), 0);
            acacia_collections_kd_tree_dispose(tree);
        }
    }

    #[test]
    fn kd_tree_build_negative_count_returns_null() {
        unsafe {
            let tree = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), -1);
            assert!(tree.is_null());
        }
    }

    #[test]
    fn collections_ffi_rejects_invalid_geometry_before_deref() {
        let fake = std::ptr::NonNull::<std::ffi::c_void>::dangling().as_ptr();
        let invalid_aabb = ffi_aabb(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ONE);
        let inverted_aabb = ffi_aabb(Vec3::splat(2.0), Vec3::ONE);

        assert!(acacia_collections_spatial_map_new(invalid_aabb, 4, 3).is_null());
        assert!(acacia_collections_spatial_map_new(unit_aabb_at(Vec3::ZERO), 0, 3).is_null());

        unsafe {
            let mut spatial_handle = FfiSpatialHandle {
                index: 0,
                generation: 0,
            };
            assert!(!acacia_collections_spatial_map_insert(
                fake,
                inverted_aabb,
                42,
                &mut spatial_handle,
            ));

            let mut values = [0u64; 1];
            assert_eq!(
                acacia_collections_spatial_map_query_sphere(
                    fake,
                    Vec3::new(f32::INFINITY, 0.0, 0.0),
                    1.0,
                    values.as_mut_ptr(),
                    values.len() as i32,
                ),
                0
            );
            assert_eq!(
                acacia_collections_spatial_map_query_sphere(
                    fake,
                    Vec3::ZERO,
                    f32::NAN,
                    values.as_mut_ptr(),
                    values.len() as i32,
                ),
                0
            );

            let points = [Vec3::new(0.0, f32::NAN, 0.0)];
            let values_in = [1u64];
            assert!(
                acacia_collections_kd_tree_build(points.as_ptr(), values_in.as_ptr(), 1).is_null()
            );

            let mut nearest = FfiNearestResult {
                value: 0,
                position: Vec3::ZERO,
                distance_sq: 0.0,
            };
            assert!(!acacia_collections_kd_tree_nearest(
                fake,
                Vec3::new(0.0, 0.0, f32::NAN),
                &mut nearest,
            ));
            assert_eq!(
                acacia_collections_kd_tree_k_nearest(fake, Vec3::ZERO, -1, &mut nearest, 1,),
                0
            );

            let aabbs = [invalid_aabb];
            assert!(
                acacia_collections_bvh_tree_build(aabbs.as_ptr(), values_in.as_ptr(), 1).is_null()
            );

            let mut bvh_handle = FfiBvhHandle {
                index: 0,
                generation: 0,
            };
            assert!(!acacia_collections_bvh_tree_insert(
                fake,
                invalid_aabb,
                7,
                &mut bvh_handle,
            ));

            let mut hits = [FfiRayHit {
                value: 0,
                distance: 0.0,
            }];
            assert_eq!(
                acacia_collections_bvh_tree_raycast(
                    fake,
                    Vec3::ZERO,
                    Vec3::ZERO,
                    1.0,
                    hits.as_mut_ptr(),
                    hits.len() as i32,
                ),
                0
            );
        }
    }

    #[test]
    fn bvh_tree_build_empty_is_ok() {
        unsafe {
            let tree = acacia_collections_bvh_tree_build(std::ptr::null(), std::ptr::null(), 0);
            assert!(!tree.is_null(), "empty bvh should still allocate");
            assert_eq!(acacia_collections_bvh_tree_len(tree), 0);
            acacia_collections_bvh_tree_dispose(tree);
        }
    }
}
