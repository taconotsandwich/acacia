use super::*;
use acacia_scripting_core::FfiRayHit;
use acacia_scripting_core::error_buffer::peek_last_error;
use std::mem::MaybeUninit;

fn ffi_aabb(min: Vec3, max: Vec3) -> FfiAabb3D {
    FfiAabb3D { min, max }
}

fn unit_aabb_at(center: Vec3) -> FfiAabb3D {
    ffi_aabb(center - Vec3::splat(0.5), center + Vec3::splat(0.5))
}

#[test]
fn spatial_map_null_safe_ops() {
    // All ops accept null with defined behavior.
    // SAFETY: every handle is null, which each export accepts as a no-op.
    unsafe {
        acacia_collections_spatial_map_dispose(std::ptr::null_mut());
        acacia_collections_spatial_map_clear(std::ptr::null_mut());
        acacia_collections_spatial_map_rebuild(std::ptr::null_mut());
        assert_eq!(acacia_collections_spatial_map_len(std::ptr::null()), 0);
        let mut handle = MaybeUninit::uninit();
        assert!(!acacia_collections_spatial_map_insert(
            std::ptr::null_mut(),
            unit_aabb_at(Vec3::ZERO),
            42,
            Some(&mut handle),
        ));
    }
}

#[test]
fn collections_outputs_name_a_null_argument() {
    let map = acacia_collections_spatial_map_new(unit_aabb_at(Vec3::ZERO), 4, 3);
    // SAFETY: `map`, `kd` and `bvh` are live handles from their constructors,
    // each disposed exactly once below.
    unsafe {
        assert!(!acacia_collections_spatial_map_insert(
            map,
            unit_aabb_at(Vec3::ZERO),
            1,
            None
        ));
        assert_eq!(peek_last_error(), "out_handle: null pointer");
        let handle = acacia_scripting_core::FfiSpatialHandle {
            index: 0,
            generation: 0,
        };
        assert!(!acacia_collections_spatial_map_remove(map, handle, None));
        assert_eq!(peek_last_error(), "out_value: null pointer");
        acacia_collections_spatial_map_dispose(map);

        let kd = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), 0);
        assert!(!acacia_collections_kd_tree_nearest(kd, Vec3::ZERO, None));
        assert_eq!(peek_last_error(), "out_result: null pointer");
        acacia_collections_kd_tree_dispose(kd);

        let bvh = acacia_collections_bvh_tree_build(std::ptr::null(), std::ptr::null(), 0);
        assert!(!acacia_collections_bvh_tree_insert(
            bvh,
            unit_aabb_at(Vec3::ZERO),
            1,
            None
        ));
        assert_eq!(peek_last_error(), "out_handle: null pointer");
        acacia_collections_bvh_tree_dispose(bvh);
    }
}

#[test]
fn kd_tree_build_empty_is_ok() {
    // SAFETY: the tree comes from the build call and is disposed once.
    unsafe {
        let tree = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), 0);
        assert!(!tree.is_null(), "empty kd-tree should still allocate");
        assert_eq!(acacia_collections_kd_tree_len(tree), 0);
        acacia_collections_kd_tree_dispose(tree);
    }
}

#[test]
fn kd_tree_build_negative_count_returns_null() {
    // SAFETY: a negative count is rejected before either pointer is read.
    unsafe {
        let tree = acacia_collections_kd_tree_build(std::ptr::null(), std::ptr::null(), -1);
        assert!(tree.is_null());
    }
    assert_eq!(peek_last_error(), "points: negative length -1");
}

#[test]
fn collections_buffers_name_a_bad_argument() {
    let fake = std::ptr::NonNull::<std::ffi::c_void>::dangling().as_ptr();
    let values = [1u64];
    let floats = [0.0f32; 4];
    let misaligned_points = floats.as_ptr().cast::<u8>().wrapping_add(1).cast::<Vec3>();
    let mut words = [0u64; 4];
    let misaligned_hits = words
        .as_mut_ptr()
        .cast::<u8>()
        .wrapping_add(4)
        .cast::<FfiRayHit>();
    let mut nearest = MaybeUninit::uninit();

    // SAFETY: every call rejects its buffer before reading or writing it or
    // dereferencing `fake`.
    unsafe {
        assert!(acacia_collections_kd_tree_build(std::ptr::null(), values.as_ptr(), 1).is_null());
        assert_eq!(peek_last_error(), "points: null pointer with length 1");
        assert!(acacia_collections_kd_tree_build(misaligned_points, values.as_ptr(), 1).is_null());
        assert_eq!(
            peek_last_error(),
            "points: misaligned pointer for alignment 4"
        );
        assert!(acacia_collections_bvh_tree_build(std::ptr::null(), values.as_ptr(), 1).is_null());
        assert_eq!(peek_last_error(), "aabbs: null pointer with length 1");

        assert_eq!(
            acacia_collections_kd_tree_k_nearest(fake, Vec3::ZERO, 1, nearest.as_mut_ptr(), -1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
        assert_eq!(
            acacia_collections_spatial_map_query_aabb(
                fake,
                unit_aabb_at(Vec3::ZERO),
                std::ptr::null_mut(),
                2,
            ),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 2");
        assert_eq!(
            acacia_collections_bvh_tree_raycast(fake, Vec3::ZERO, Vec3::X, 1.0, misaligned_hits, 1),
            0
        );
        assert_eq!(
            peek_last_error(),
            "out_buf: misaligned pointer for alignment 8"
        );
    }
}

#[test]
fn collections_ffi_rejects_invalid_geometry_before_deref() {
    let fake = std::ptr::NonNull::<std::ffi::c_void>::dangling().as_ptr();
    let invalid_aabb = ffi_aabb(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ONE);
    let inverted_aabb = ffi_aabb(Vec3::splat(2.0), Vec3::ONE);

    assert!(acacia_collections_spatial_map_new(invalid_aabb, 4, 3).is_null());
    assert!(acacia_collections_spatial_map_new(unit_aabb_at(Vec3::ZERO), 0, 3).is_null());

    // SAFETY: every call rejects its geometry before dereferencing `fake`;
    // the buffers are live locals of the stated lengths.
    unsafe {
        let mut spatial_handle = MaybeUninit::uninit();
        assert!(!acacia_collections_spatial_map_insert(
            fake,
            inverted_aabb,
            42,
            Some(&mut spatial_handle),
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
        assert!(acacia_collections_kd_tree_build(points.as_ptr(), values_in.as_ptr(), 1).is_null());

        let mut nearest = MaybeUninit::uninit();
        assert!(!acacia_collections_kd_tree_nearest(
            fake,
            Vec3::new(0.0, 0.0, f32::NAN),
            Some(&mut nearest),
        ));
        assert_eq!(
            acacia_collections_kd_tree_k_nearest(fake, Vec3::ZERO, -1, nearest.as_mut_ptr(), 1),
            0
        );

        let aabbs = [invalid_aabb];
        assert!(acacia_collections_bvh_tree_build(aabbs.as_ptr(), values_in.as_ptr(), 1).is_null());

        let mut bvh_handle = MaybeUninit::uninit();
        assert!(!acacia_collections_bvh_tree_insert(
            fake,
            invalid_aabb,
            7,
            Some(&mut bvh_handle),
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
    // SAFETY: the tree comes from the build call and is disposed once.
    unsafe {
        let tree = acacia_collections_bvh_tree_build(std::ptr::null(), std::ptr::null(), 0);
        assert!(!tree.is_null(), "empty bvh should still allocate");
        assert_eq!(acacia_collections_bvh_tree_len(tree), 0);
        acacia_collections_bvh_tree_dispose(tree);
    }
}
