use super::*;
use crate::ffi_types::FfiBvhHandle;
use crate::ffi_types::FfiFrustum;
use crate::ffi_types::FfiNearestResult3D;
use crate::ffi_types::FfiPlane;
use crate::ffi_types::FfiRayHit;
use crate::ffi_types::FfiSpatialHandle;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use std::mem::MaybeUninit;

fn ffi_aabb(min: Vec3, max: Vec3) -> FfiAabb3D {
    FfiAabb3D { min, max }
}

fn unit_aabb_at(center: Vec3) -> FfiAabb3D {
    ffi_aabb(center - Vec3::splat(0.5), center + Vec3::splat(0.5))
}

fn blank_spatial_handle() -> FfiSpatialHandle {
    FfiSpatialHandle {
        index: 0,
        generation: 0,
    }
}

fn blank_bvh_handle() -> FfiBvhHandle {
    FfiBvhHandle {
        index: 0,
        generation: 0,
    }
}

fn blank_nearest() -> FfiNearestResult3D {
    FfiNearestResult3D {
        value: 0,
        position: Vec3::ZERO,
        distance_sq: 0.0,
    }
}

fn empty_kd_tree() -> u64 {
    // SAFETY: a zero count reads neither pointer.
    unsafe { acacia_collections_kd_tree3d_build(std::ptr::null(), std::ptr::null(), 0) }
}

fn empty_bvh_tree() -> u64 {
    // SAFETY: a zero count reads neither pointer.
    unsafe { acacia_collections_bvh_tree3d_build(std::ptr::null(), std::ptr::null(), 0) }
}

#[test]
fn spatial_map_zero_handle_ops_are_no_ops() {
    crate::register();
    acacia_collections_spatial_map3d_dispose(0);
    acacia_collections_spatial_map3d_clear(0);
    acacia_collections_spatial_map3d_rebuild(0);
    assert_eq!(acacia_collections_spatial_map3d_len(0), 0);
    let mut handle = blank_spatial_handle();
    assert!(!acacia_collections_spatial_map3d_insert(
        0,
        unit_aabb_at(Vec3::ZERO),
        42,
        Out::from(&mut handle),
    ));
}

#[test]
fn collections_refuse_stale_double_disposed_and_forged_handles() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vec3::ZERO), 4, 3);
    let kd = empty_kd_tree();
    let bvh = empty_bvh_tree();
    for live in [map, kd, bvh] {
        assert_ne!(live, 0);
    }
    let mut handle = blank_spatial_handle();
    assert!(acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vec3::ZERO),
        7,
        Out::from(&mut handle),
    ));

    // A forged id keeps the slot index but flips a generation bit.
    let forged = map ^ (1 << 32);
    assert_eq!(acacia_collections_spatial_map3d_len(forged), 0);
    acacia_collections_spatial_map3d_dispose(forged);
    assert_eq!(acacia_collections_spatial_map3d_len(map), 1);

    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_kd_tree3d_dispose(kd);
    acacia_collections_bvh_tree3d_dispose(bvh);
    // A second dispose finds nothing to free.
    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_kd_tree3d_dispose(kd);
    acacia_collections_bvh_tree3d_dispose(bvh);

    assert_eq!(acacia_collections_spatial_map3d_len(map), 0);
    assert!(!acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vec3::ZERO),
        8,
        Out::from(&mut handle),
    ));
    acacia_collections_spatial_map3d_clear(map);
    assert_eq!(acacia_collections_kd_tree3d_len(kd), 0);
    let mut nearest = blank_nearest();
    assert!(!acacia_collections_kd_tree3d_nearest(
        kd,
        Vec3::ZERO,
        Out::from(&mut nearest)
    ));
    assert_eq!(acacia_collections_bvh_tree3d_len(bvh), 0);
    let mut bvh_handle = blank_bvh_handle();
    assert!(!acacia_collections_bvh_tree3d_insert(
        bvh,
        unit_aabb_at(Vec3::ZERO),
        9,
        Out::from(&mut bvh_handle),
    ));
    acacia_collections_bvh_tree3d_rebuild(bvh);

    let fresh = acacia_collections_spatial_map3d_new(unit_aabb_at(Vec3::ZERO), 4, 3);
    assert_ne!(fresh, map, "a disposed handle is never issued again");
    assert_eq!(acacia_collections_spatial_map3d_len(fresh), 0);
    acacia_collections_spatial_map3d_dispose(fresh);
}

#[test]
fn collections_outputs_name_a_null_argument() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vec3::ZERO), 4, 3);
    assert!(!acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vec3::ZERO),
        1,
        Out::null()
    ));
    assert_eq!(peek_last_error(), "out_handle: null pointer");
    let handle = crate::ffi_types::FfiSpatialHandle {
        index: 0,
        generation: 0,
    };
    assert!(!acacia_collections_spatial_map3d_remove(map, handle, Out::null()));
    assert_eq!(peek_last_error(), "out_value: null pointer");
    acacia_collections_spatial_map3d_dispose(map);

    let kd = empty_kd_tree();
    assert!(!acacia_collections_kd_tree3d_nearest(kd, Vec3::ZERO, Out::null()));
    assert_eq!(peek_last_error(), "out_result: null pointer");
    acacia_collections_kd_tree3d_dispose(kd);

    let bvh = empty_bvh_tree();
    assert!(!acacia_collections_bvh_tree3d_insert(
        bvh,
        unit_aabb_at(Vec3::ZERO),
        1,
        Out::null()
    ));
    assert_eq!(peek_last_error(), "out_handle: null pointer");
    acacia_collections_bvh_tree3d_dispose(bvh);
}

#[test]
fn kd_tree_build_empty_is_ok() {
    crate::register();
    let tree = empty_kd_tree();
    assert_ne!(tree, 0, "empty kd-tree should still allocate");
    assert_eq!(acacia_collections_kd_tree3d_len(tree), 0);
    acacia_collections_kd_tree3d_dispose(tree);
}

#[test]
fn kd_tree_build_negative_count_returns_zero() {
    crate::register();
    // SAFETY: a negative count is rejected before either pointer is read.
    let tree = unsafe { acacia_collections_kd_tree3d_build(std::ptr::null(), std::ptr::null(), -1) };
    assert_eq!(tree, 0);
    assert_eq!(peek_last_error(), "points: negative length -1");
}

#[test]
fn collections_buffers_name_a_bad_argument() {
    crate::register();
    let values = [1u64];
    let floats = [0.0f32; 4];
    let misaligned_points = floats.as_ptr().cast::<u8>().wrapping_add(1).cast::<Vec3>();
    let mut words = [0u64; 4];
    let misaligned_hits = words.as_mut_ptr().cast::<u8>().wrapping_add(4).cast::<FfiRayHit>();
    let mut nearest = MaybeUninit::uninit();

    // SAFETY: every call rejects its buffer before reading or writing it;
    // the buffers are checked before the handle, so handle `0` reaches them.
    unsafe {
        assert_eq!(
            acacia_collections_kd_tree3d_build(std::ptr::null(), values.as_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "points: null pointer with length 1");
        assert_eq!(
            acacia_collections_kd_tree3d_build(misaligned_points, values.as_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "points: misaligned pointer for alignment 4");
        assert_eq!(
            acacia_collections_bvh_tree3d_build(std::ptr::null(), values.as_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "aabbs: null pointer with length 1");

        assert_eq!(
            acacia_collections_kd_tree3d_k_nearest(0, Vec3::ZERO, 1, nearest.as_mut_ptr(), -1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
        assert_eq!(
            acacia_collections_spatial_map3d_query_aabb(0, unit_aabb_at(Vec3::ZERO), std::ptr::null_mut(), 2,),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 2");
        assert_eq!(
            acacia_collections_bvh_tree3d_raycast(0, Vec3::ZERO, Vec3::X, 1.0, misaligned_hits, 1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: misaligned pointer for alignment 8");
    }
}

#[test]
fn collections_ffi_rejects_invalid_geometry() {
    crate::register();
    let invalid_aabb = ffi_aabb(Vec3::new(f32::NAN, 0.0, 0.0), Vec3::ONE);
    let inverted_aabb = ffi_aabb(Vec3::splat(2.0), Vec3::ONE);

    assert_eq!(acacia_collections_spatial_map3d_new(invalid_aabb, 4, 3), 0);
    assert_eq!(acacia_collections_spatial_map3d_new(unit_aabb_at(Vec3::ZERO), 0, 3), 0);

    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vec3::ZERO), 4, 3);
    let kd = empty_kd_tree();
    let bvh = empty_bvh_tree();

    let mut spatial_handle = blank_spatial_handle();
    assert!(!acacia_collections_spatial_map3d_insert(
        map,
        inverted_aabb,
        42,
        Out::from(&mut spatial_handle),
    ));
    assert_eq!(acacia_collections_spatial_map3d_len(map), 0);

    let mut nearest = blank_nearest();
    assert!(!acacia_collections_kd_tree3d_nearest(
        kd,
        Vec3::new(0.0, 0.0, f32::NAN),
        Out::from(&mut nearest),
    ));

    let mut bvh_handle = blank_bvh_handle();
    assert!(!acacia_collections_bvh_tree3d_insert(
        bvh,
        invalid_aabb,
        7,
        Out::from(&mut bvh_handle),
    ));
    assert_eq!(acacia_collections_bvh_tree3d_len(bvh), 0);

    // SAFETY: every buffer is a live local of the stated length.
    unsafe {
        let mut values = [0u64; 1];
        assert_eq!(
            acacia_collections_spatial_map3d_query_sphere(
                map,
                Vec3::new(f32::INFINITY, 0.0, 0.0),
                1.0,
                values.as_mut_ptr(),
                values.len() as i32,
            ),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map3d_query_sphere(
                map,
                Vec3::ZERO,
                f32::NAN,
                values.as_mut_ptr(),
                values.len() as i32,
            ),
            0
        );

        let points = [Vec3::new(0.0, f32::NAN, 0.0)];
        let values_in = [1u64];
        assert_eq!(
            acacia_collections_kd_tree3d_build(points.as_ptr(), values_in.as_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree3d_k_nearest(kd, Vec3::ZERO, -1, &raw mut nearest, 1),
            0
        );

        let aabbs = [invalid_aabb];
        assert_eq!(
            acacia_collections_bvh_tree3d_build(aabbs.as_ptr(), values_in.as_ptr(), 1),
            0
        );

        let mut hits = [FfiRayHit {
            value: 0,
            distance: 0.0,
        }];
        assert_eq!(
            acacia_collections_bvh_tree3d_raycast(
                bvh,
                Vec3::ZERO,
                Vec3::ZERO,
                1.0,
                hits.as_mut_ptr(),
                hits.len() as i32,
            ),
            0
        );
    }

    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_kd_tree3d_dispose(kd);
    acacia_collections_bvh_tree3d_dispose(bvh);
}

#[test]
fn bvh_tree_build_empty_is_ok() {
    crate::register();
    let tree = empty_bvh_tree();
    assert_ne!(tree, 0, "empty bvh should still allocate");
    assert_eq!(acacia_collections_bvh_tree3d_len(tree), 0);
    acacia_collections_bvh_tree3d_dispose(tree);
}

/// Six planes bounding the cube of half-extent `r` around the origin.
fn cube_frustum(r: f32) -> FfiFrustum {
    let plane = |normal: Vec3| FfiPlane { normal, d: r };
    FfiFrustum {
        left: plane(Vec3::X),
        right: plane(-Vec3::X),
        bottom: plane(Vec3::Y),
        top: plane(-Vec3::Y),
        near: plane(Vec3::Z),
        far: plane(-Vec3::Z),
    }
}

#[test]
fn insert_batch_takes_a_batch_whole_or_not_at_all() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(ffi_aabb(Vec3::splat(-8.0), Vec3::splat(8.0)), 4, 3);
    let bvh = empty_bvh_tree();
    let good = [unit_aabb_at(Vec3::ZERO), unit_aabb_at(Vec3::X * 4.0)];
    let bad = [unit_aabb_at(Vec3::ZERO), ffi_aabb(Vec3::ONE, Vec3::ZERO)];
    let values = [1u64, 2];

    // SAFETY: each array holds `count` items, and a zero count reads neither pointer.
    unsafe {
        assert!(!acacia_collections_spatial_map3d_insert_batch(
            map,
            bad.as_ptr(),
            values.as_ptr(),
            2
        ));
        assert_eq!(peek_last_error(), "AABB min must be <= max componentwise");
        assert!(!acacia_collections_bvh_tree3d_insert_batch(
            bvh,
            bad.as_ptr(),
            values.as_ptr(),
            2
        ));
        assert_eq!(acacia_collections_spatial_map3d_len(map), 0);
        assert_eq!(acacia_collections_bvh_tree3d_len(bvh), 0);

        assert!(!acacia_collections_spatial_map3d_insert_batch(
            map,
            good.as_ptr(),
            values.as_ptr(),
            -1
        ));
        assert!(!acacia_collections_bvh_tree3d_insert_batch(
            bvh,
            std::ptr::null(),
            values.as_ptr(),
            2
        ));
        assert!(!acacia_collections_spatial_map3d_insert_batch(
            0,
            good.as_ptr(),
            values.as_ptr(),
            2
        ));

        assert!(acacia_collections_spatial_map3d_insert_batch(
            map,
            std::ptr::null(),
            std::ptr::null(),
            0
        ));
        assert!(acacia_collections_spatial_map3d_insert_batch(
            map,
            good.as_ptr(),
            values.as_ptr(),
            2
        ));
        assert!(acacia_collections_bvh_tree3d_insert_batch(
            bvh,
            good.as_ptr(),
            values.as_ptr(),
            2
        ));
    }
    assert_eq!(acacia_collections_spatial_map3d_len(map), 2);
    assert_eq!(acacia_collections_bvh_tree3d_len(bvh), 2);
    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_bvh_tree3d_dispose(bvh);
}

#[test]
fn query_frustum_refuses_planes_that_are_not_finite() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(ffi_aabb(Vec3::splat(-8.0), Vec3::splat(8.0)), 4, 3);
    let mut handle = blank_spatial_handle();
    assert!(acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vec3::ZERO),
        5,
        Out::from(&mut handle),
    ));
    let mut out = [0u64; 2];
    let mut broken = cube_frustum(2.0);
    broken.far.d = f32::NAN;
    // SAFETY: `out` holds two slots.
    unsafe {
        assert_eq!(
            acacia_collections_spatial_map3d_query_frustum(map, broken, out.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "frustum planes must contain only finite values");
        broken = cube_frustum(2.0);
        broken.left.normal.y = f32::INFINITY;
        assert_eq!(
            acacia_collections_spatial_map3d_query_frustum(map, broken, out.as_mut_ptr(), 2),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map3d_query_frustum(map, cube_frustum(2.0), out.as_mut_ptr(), 2),
            1
        );
        assert_eq!(out[0], 5);
        assert_eq!(
            acacia_collections_spatial_map3d_query_frustum(0, cube_frustum(2.0), out.as_mut_ptr(), 2),
            0
        );
    }
    acacia_collections_spatial_map3d_dispose(map);
}

#[test]
fn bvh_query_sphere_refuses_a_bad_sphere() {
    crate::register();
    let bvh = empty_bvh_tree();
    let mut handle = blank_bvh_handle();
    assert!(acacia_collections_bvh_tree3d_insert(
        bvh,
        unit_aabb_at(Vec3::ZERO),
        9,
        Out::from(&mut handle),
    ));
    let mut out = [0u64; 2];
    // SAFETY: `out` holds two slots.
    unsafe {
        let nan = Vec3::new(f32::NAN, 0.0, 0.0);
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, nan, 1.0, out.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "sphere center must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, Vec3::ZERO, -1.0, out.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, Vec3::ZERO, 1.0, out.as_mut_ptr(), -1),
            0
        );
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, Vec3::ZERO, 1.0, out.as_mut_ptr(), 2),
            1
        );
        assert_eq!(out[0], 9);
    }
    acacia_collections_bvh_tree3d_dispose(bvh);
}
