use super::*;
use crate::ffi_types::{
    FfiBvhHandle, FfiFrustum, FfiNearestResult2D, FfiNearestResult3D, FfiPlane, FfiRayHit, FfiSpatialHandle,
};
use acacia_core::{Vector2, Vector3};
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use std::mem::MaybeUninit;

fn ffi_aabb(min: Vector3, max: Vector3) -> FfiAabb3D {
    FfiAabb3D { min, max }
}

fn unit_aabb_at(center: Vector3) -> FfiAabb3D {
    ffi_aabb(center - Vector3::splat(0.5), center + Vector3::splat(0.5))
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
        position: Vector3::ZERO,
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
        unit_aabb_at(Vector3::ZERO),
        42,
        Out::from(&mut handle),
    ));
}

#[test]
fn collections_refuse_stale_double_disposed_and_forged_handles() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vector3::ZERO), 4, 3);
    let kd = empty_kd_tree();
    let bvh = empty_bvh_tree();
    for live in [map, kd, bvh] {
        assert_ne!(live, 0);
    }
    let mut handle = blank_spatial_handle();
    assert!(acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vector3::ZERO),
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
        unit_aabb_at(Vector3::ZERO),
        8,
        Out::from(&mut handle),
    ));
    acacia_collections_spatial_map3d_clear(map);
    assert_eq!(acacia_collections_kd_tree3d_len(kd), 0);
    let mut nearest = blank_nearest();
    assert!(!acacia_collections_kd_tree3d_nearest(
        kd,
        Vector3::ZERO,
        Out::from(&mut nearest)
    ));
    assert_eq!(acacia_collections_bvh_tree3d_len(bvh), 0);
    let mut bvh_handle = blank_bvh_handle();
    assert!(!acacia_collections_bvh_tree3d_insert(
        bvh,
        unit_aabb_at(Vector3::ZERO),
        9,
        Out::from(&mut bvh_handle),
    ));
    acacia_collections_bvh_tree3d_rebuild(bvh);

    let fresh = acacia_collections_spatial_map3d_new(unit_aabb_at(Vector3::ZERO), 4, 3);
    assert_ne!(fresh, map, "a disposed handle is never issued again");
    assert_eq!(acacia_collections_spatial_map3d_len(fresh), 0);
    acacia_collections_spatial_map3d_dispose(fresh);
}

#[test]
fn collections_outputs_name_a_null_argument() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vector3::ZERO), 4, 3);
    assert!(!acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vector3::ZERO),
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
    assert!(!acacia_collections_kd_tree3d_nearest(kd, Vector3::ZERO, Out::null()));
    assert_eq!(peek_last_error(), "out_result: null pointer");
    acacia_collections_kd_tree3d_dispose(kd);

    let bvh = empty_bvh_tree();
    assert!(!acacia_collections_bvh_tree3d_insert(
        bvh,
        unit_aabb_at(Vector3::ZERO),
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
    let misaligned_points = floats.as_ptr().cast::<u8>().wrapping_add(1).cast::<Vector3>();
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
            acacia_collections_kd_tree3d_k_nearest(0, Vector3::ZERO, 1, nearest.as_mut_ptr(), -1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
        assert_eq!(
            acacia_collections_spatial_map3d_query_aabb(0, unit_aabb_at(Vector3::ZERO), std::ptr::null_mut(), 2,),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 2");
        assert_eq!(
            acacia_collections_bvh_tree3d_raycast_all(0, Vector3::ZERO, Vector3::UNIT_X, 1.0, misaligned_hits, 1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: misaligned pointer for alignment 8");
    }
}

#[test]
fn collections_ffi_rejects_invalid_geometry() {
    crate::register();
    let invalid_aabb = ffi_aabb(Vector3::new(f32::NAN, 0.0, 0.0), Vector3::ONE);
    let inverted_aabb = ffi_aabb(Vector3::splat(2.0), Vector3::ONE);

    assert_eq!(acacia_collections_spatial_map3d_new(invalid_aabb, 4, 3), 0);
    assert_eq!(
        acacia_collections_spatial_map3d_new(unit_aabb_at(Vector3::ZERO), 0, 3),
        0
    );

    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vector3::ZERO), 4, 3);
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
        Vector3::new(0.0, 0.0, f32::NAN),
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
                Vector3::new(f32::INFINITY, 0.0, 0.0),
                1.0,
                values.as_mut_ptr(),
                values.len() as i32,
            ),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map3d_query_sphere(
                map,
                Vector3::ZERO,
                f32::NAN,
                values.as_mut_ptr(),
                values.len() as i32,
            ),
            0
        );

        let points = [Vector3::new(0.0, f32::NAN, 0.0)];
        let values_in = [1u64];
        assert_eq!(
            acacia_collections_kd_tree3d_build(points.as_ptr(), values_in.as_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree3d_k_nearest(kd, Vector3::ZERO, -1, &raw mut nearest, 1),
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
            acacia_collections_bvh_tree3d_raycast_all(
                bvh,
                Vector3::ZERO,
                Vector3::ZERO,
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
    let plane = |normal: Vector3| FfiPlane { normal, d: r };
    FfiFrustum {
        left: plane(Vector3::UNIT_X),
        right: plane(-Vector3::UNIT_X),
        bottom: plane(Vector3::UNIT_Y),
        top: plane(-Vector3::UNIT_Y),
        near: plane(Vector3::UNIT_Z),
        far: plane(-Vector3::UNIT_Z),
    }
}

#[test]
fn insert_batch_takes_a_batch_whole_or_not_at_all() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(ffi_aabb(Vector3::splat(-8.0), Vector3::splat(8.0)), 4, 3);
    let bvh = empty_bvh_tree();
    let good = [unit_aabb_at(Vector3::ZERO), unit_aabb_at(Vector3::UNIT_X * 4.0)];
    let bad = [unit_aabb_at(Vector3::ZERO), ffi_aabb(Vector3::ONE, Vector3::ZERO)];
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
    let map = acacia_collections_spatial_map3d_new(ffi_aabb(Vector3::splat(-8.0), Vector3::splat(8.0)), 4, 3);
    let mut handle = blank_spatial_handle();
    assert!(acacia_collections_spatial_map3d_insert(
        map,
        unit_aabb_at(Vector3::ZERO),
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
        unit_aabb_at(Vector3::ZERO),
        9,
        Out::from(&mut handle),
    ));
    let mut out = [0u64; 2];
    // SAFETY: `out` holds two slots.
    unsafe {
        let nan = Vector3::new(f32::NAN, 0.0, 0.0);
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, nan, 1.0, out.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "sphere center must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, Vector3::ZERO, -1.0, out.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, Vector3::ZERO, 1.0, out.as_mut_ptr(), -1),
            0
        );
        assert_eq!(
            acacia_collections_bvh_tree3d_query_sphere(bvh, Vector3::ZERO, 1.0, out.as_mut_ptr(), 2),
            1
        );
        assert_eq!(out[0], 9);
    }
    acacia_collections_bvh_tree3d_dispose(bvh);
}

fn unit_rect_at(center: Vector2) -> FfiRect {
    FfiRect {
        min: (center - Vector2::splat(0.5)),
        max: (center + Vector2::splat(0.5)),
    }
}

fn blank_nearest_2d() -> FfiNearestResult2D {
    FfiNearestResult2D {
        value: 0,
        position: Vector2::ZERO,
        distance_sq: 0.0,
    }
}

#[test]
fn two_d_containers_ignore_dead_handles() {
    crate::register();
    acacia_collections_spatial_map2d_dispose(0);
    acacia_collections_spatial_map2d_clear(0);
    acacia_collections_spatial_map2d_rebuild(0);
    assert!(!acacia_collections_spatial_map2d_update(
        0,
        blank_spatial_handle(),
        unit_rect_at(Vector2::ZERO)
    ));
    assert_eq!(acacia_collections_spatial_map2d_len(0), 0);
    let mut handle = blank_spatial_handle();
    assert!(!acacia_collections_spatial_map2d_insert(
        0,
        unit_rect_at(Vector2::ZERO),
        1,
        Out::from(&mut handle)
    ));
    let mut value = 0u64;
    assert!(!acacia_collections_spatial_map2d_remove(
        0,
        handle,
        Out::from(&mut value)
    ));
    let rects = [unit_rect_at(Vector2::ZERO)];
    let values = [1u64];
    let mut buf = [0u64; 1];
    let mut results = [blank_nearest_2d()];
    // SAFETY: every pointer is a live local of the stated length.
    unsafe {
        assert!(!acacia_collections_spatial_map2d_insert_batch(
            0,
            rects.as_ptr(),
            values.as_ptr(),
            1
        ));
        assert_eq!(
            acacia_collections_spatial_map2d_query_rect(0, rects[0], buf.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map2d_query_circle(0, Vector2::ZERO, 1.0, buf.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree2d_k_nearest(0, Vector2::ZERO, 1, results.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree2d_within_radius(0, Vector2::ZERO, 1.0, results.as_mut_ptr(), 1),
            0
        );
    }
    assert!(!acacia_collections_kd_tree2d_nearest(
        0,
        Vector2::ZERO,
        Out::from(&mut results[0])
    ));
    acacia_collections_kd_tree2d_dispose(0);
    assert_eq!(acacia_collections_kd_tree2d_len(0), 0);
}

#[test]
fn two_d_containers_refuse_bad_geometry_and_buffers() {
    crate::register();
    let inverted = FfiRect {
        min: Vector2::ONE,
        max: Vector2::ZERO,
    };
    let not_finite = FfiRect {
        min: Vector2::new(f32::NAN, 0.0),
        max: Vector2::ONE,
    };
    assert_eq!(acacia_collections_spatial_map2d_new(inverted, 4, 3), 0);
    assert_eq!(peek_last_error(), "rect min must be <= max componentwise");
    assert_eq!(acacia_collections_spatial_map2d_new(not_finite, 4, 3), 0);
    assert_eq!(peek_last_error(), "rect bounds must contain only finite values");
    assert_eq!(
        acacia_collections_spatial_map2d_new(unit_rect_at(Vector2::ZERO), 0, 3),
        0
    );
    assert_eq!(peek_last_error(), "max leaf elements must be positive");

    let map = acacia_collections_spatial_map2d_new(unit_rect_at(Vector2::ZERO), 4, 3);
    assert_ne!(map, 0);
    let mut handle = blank_spatial_handle();
    assert!(!acacia_collections_spatial_map2d_insert(
        map,
        inverted,
        1,
        Out::from(&mut handle)
    ));
    assert!(!acacia_collections_spatial_map2d_insert(
        map,
        unit_rect_at(Vector2::ZERO),
        1,
        Out::null()
    ));
    assert_eq!(peek_last_error(), "out_handle: null pointer");
    assert!(acacia_collections_spatial_map2d_insert(
        map,
        unit_rect_at(Vector2::ZERO),
        1,
        Out::from(&mut handle)
    ));
    assert!(!acacia_collections_spatial_map2d_remove(map, handle, Out::null()));
    assert_eq!(peek_last_error(), "out_value: null pointer");
    assert!(!acacia_collections_spatial_map2d_update(map, handle, not_finite));
    assert!(!acacia_collections_spatial_map2d_update(
        map,
        blank_spatial_handle(),
        unit_rect_at(Vector2::ZERO)
    ));

    let mut buf = [0u64; 2];
    let batch = [unit_rect_at(Vector2::splat(0.25)), inverted];
    let batch_values = [2u64, 3];
    // SAFETY: every pointer is a live local of the stated length, or null with
    // a length the call refuses before reading.
    unsafe {
        assert!(!acacia_collections_spatial_map2d_insert_batch(
            map,
            batch.as_ptr(),
            batch_values.as_ptr(),
            2
        ));
        assert!(!acacia_collections_spatial_map2d_insert_batch(
            map,
            std::ptr::null(),
            batch_values.as_ptr(),
            1
        ));
        assert_eq!(peek_last_error(), "rects: null pointer with length 1");
        assert_eq!(acacia_collections_spatial_map2d_len(map), 1);
        assert_eq!(
            acacia_collections_spatial_map2d_query_rect(map, unit_rect_at(Vector2::ZERO), buf.as_mut_ptr(), 2),
            1
        );
        assert_eq!(
            acacia_collections_spatial_map2d_query_rect(map, not_finite, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map2d_query_rect(map, unit_rect_at(Vector2::ZERO), buf.as_mut_ptr(), -1),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map2d_query_circle(map, Vector2::new(f32::NAN, 0.0), 1.0, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "circle center must contain only finite values");
        assert_eq!(
            acacia_collections_spatial_map2d_query_circle(map, Vector2::ZERO, -1.0, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
        assert_eq!(
            acacia_collections_spatial_map2d_query_circle(map, Vector2::ZERO, 1.0, std::ptr::null_mut(), 1),
            0
        );
    }
    acacia_collections_spatial_map2d_dispose(map);

    let bad_points = [Vector2::new(0.0, f32::INFINITY)];
    let one_point = [Vector2::ZERO];
    let one_value = [7u64];
    let mut results = [blank_nearest_2d()];
    // SAFETY: every pointer is a live local of the stated length, or null with
    // a length the call refuses before reading.
    unsafe {
        assert_eq!(
            acacia_collections_kd_tree2d_build(bad_points.as_ptr(), one_value.as_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "kd-tree points must contain only finite values");
        assert_eq!(
            acacia_collections_kd_tree2d_build(std::ptr::null(), one_value.as_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "points: null pointer with length 1");
        assert_eq!(
            acacia_collections_kd_tree2d_build(one_point.as_ptr(), std::ptr::null(), 1),
            0
        );
        assert_eq!(peek_last_error(), "values: null pointer with length 1");
        let tree = acacia_collections_kd_tree2d_build(one_point.as_ptr(), one_value.as_ptr(), 1);
        assert_ne!(tree, 0);
        assert!(!acacia_collections_kd_tree2d_nearest(tree, Vector2::ZERO, Out::null()));
        assert!(!acacia_collections_kd_tree2d_nearest(
            tree,
            Vector2::splat(f32::NAN),
            Out::from(&mut results[0])
        ));
        assert_eq!(peek_last_error(), "kd-tree query must contain only finite values");
        assert_eq!(
            acacia_collections_kd_tree2d_k_nearest(tree, Vector2::ZERO, -1, results.as_mut_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "k must be non-negative");
        assert_eq!(
            acacia_collections_kd_tree2d_k_nearest(tree, Vector2::splat(f32::NAN), 1, results.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree2d_k_nearest(tree, Vector2::ZERO, 1, std::ptr::null_mut(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree2d_within_radius(tree, Vector2::ZERO, f32::NAN, results.as_mut_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
        assert_eq!(
            acacia_collections_kd_tree2d_within_radius(tree, Vector2::splat(f32::NAN), 1.0, results.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree2d_within_radius(tree, Vector2::ZERO, 1.0, results.as_mut_ptr(), -1),
            0
        );
        assert_eq!(
            acacia_collections_kd_tree2d_within_radius(tree, Vector2::ZERO, 1.0, results.as_mut_ptr(), 1),
            1
        );
        assert_eq!(results[0].value, 7);
        acacia_collections_kd_tree2d_dispose(tree);
    }
}

#[test]
fn point_first_hit_and_nearest_queries_refuse_bad_input() {
    crate::register();
    let map = acacia_collections_spatial_map3d_new(unit_aabb_at(Vector3::ZERO), 4, 3);
    let plane = acacia_collections_spatial_map2d_new(unit_rect_at(Vector2::ZERO), 4, 3);
    let tree = empty_bvh_tree();
    let mut hit = FfiRayHit {
        value: 0,
        distance: 0.0,
    };
    let mut nearest = blank_nearest();
    let mut nearest_2d = blank_nearest_2d();
    let mut values = [0u64; 1];

    for live in [0, map] {
        assert!(!acacia_collections_spatial_map3d_raycast(
            live,
            Vector3::ZERO,
            Vector3::UNIT_X,
            1.0,
            Out::null()
        ));
        assert!(!acacia_collections_spatial_map3d_nearest(
            live,
            Vector3::ZERO,
            Out::null()
        ));
    }
    assert_eq!(peek_last_error(), "out_result: null pointer");
    assert!(!acacia_collections_spatial_map3d_raycast(
        map,
        Vector3::splat(f32::NAN),
        Vector3::UNIT_X,
        1.0,
        Out::from(&mut hit)
    ));
    assert_eq!(peek_last_error(), "ray origin must contain only finite values");
    assert!(!acacia_collections_spatial_map3d_raycast(
        map,
        Vector3::ZERO,
        Vector3::ZERO,
        1.0,
        Out::from(&mut hit)
    ));
    assert_eq!(peek_last_error(), "ray direction must be finite and non-zero");
    assert!(!acacia_collections_spatial_map3d_raycast(
        map,
        Vector3::ZERO,
        Vector3::UNIT_X,
        0.0,
        Out::from(&mut hit)
    ));
    assert_eq!(peek_last_error(), "max distance must be finite and positive");
    assert!(!acacia_collections_spatial_map3d_nearest(
        map,
        Vector3::splat(f32::NAN),
        Out::from(&mut nearest)
    ));
    assert_eq!(peek_last_error(), "point must contain only finite values");
    assert!(!acacia_collections_spatial_map3d_nearest(
        map,
        Vector3::ZERO,
        Out::from(&mut nearest)
    ));

    assert!(!acacia_collections_spatial_map2d_raycast(
        plane,
        Vector2::ZERO,
        Vector2::UNIT_X,
        1.0,
        Out::null()
    ));
    assert_eq!(peek_last_error(), "out_hit: null pointer");
    assert!(!acacia_collections_spatial_map2d_raycast(
        plane,
        Vector2::ZERO,
        Vector2::new(f32::INFINITY, 0.0),
        1.0,
        Out::from(&mut hit)
    ));
    assert_eq!(peek_last_error(), "ray direction must be finite and non-zero");
    assert!(!acacia_collections_spatial_map2d_raycast(
        plane,
        Vector2::ZERO,
        Vector2::UNIT_X,
        f32::INFINITY,
        Out::from(&mut hit)
    ));
    assert!(!acacia_collections_spatial_map2d_nearest(
        plane,
        Vector2::ZERO,
        Out::null()
    ));
    assert!(!acacia_collections_spatial_map2d_nearest(
        plane,
        Vector2::splat(f32::NAN),
        Out::from(&mut nearest_2d)
    ));
    assert!(!acacia_collections_spatial_map2d_nearest(
        plane,
        Vector2::ZERO,
        Out::from(&mut nearest_2d)
    ));
    assert!(!acacia_collections_spatial_map2d_nearest(
        0,
        Vector2::ZERO,
        Out::from(&mut nearest_2d)
    ));
    assert!(!acacia_collections_spatial_map2d_raycast(
        0,
        Vector2::ZERO,
        Vector2::UNIT_X,
        1.0,
        Out::from(&mut hit)
    ));

    assert!(!acacia_collections_bvh_tree3d_raycast(
        tree,
        Vector3::ZERO,
        Vector3::UNIT_X,
        1.0,
        Out::null()
    ));
    assert!(!acacia_collections_bvh_tree3d_raycast(
        tree,
        Vector3::ZERO,
        Vector3::splat(f32::NAN),
        1.0,
        Out::from(&mut hit)
    ));
    assert!(!acacia_collections_bvh_tree3d_raycast(
        tree,
        Vector3::ZERO,
        Vector3::UNIT_X,
        1.0,
        Out::from(&mut hit)
    ));
    assert!(!acacia_collections_bvh_tree3d_raycast(
        0,
        Vector3::ZERO,
        Vector3::UNIT_X,
        1.0,
        Out::from(&mut hit)
    ));
    assert!(!acacia_collections_bvh_tree3d_nearest(tree, Vector3::ZERO, Out::null()));
    assert!(!acacia_collections_bvh_tree3d_nearest(
        tree,
        Vector3::splat(f32::NAN),
        Out::from(&mut nearest)
    ));
    assert!(!acacia_collections_bvh_tree3d_nearest(
        tree,
        Vector3::ZERO,
        Out::from(&mut nearest)
    ));
    assert!(!acacia_collections_bvh_tree3d_nearest(
        0,
        Vector3::ZERO,
        Out::from(&mut nearest)
    ));

    // SAFETY: every pointer is a live local of the stated length, or null with
    // a length the call refuses before writing.
    unsafe {
        assert_eq!(
            acacia_collections_spatial_map3d_query_point(map, Vector3::splat(f32::NAN), values.as_mut_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "point must contain only finite values");
        assert_eq!(
            acacia_collections_spatial_map3d_query_point(map, Vector3::ZERO, std::ptr::null_mut(), 1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 1");
        assert_eq!(
            acacia_collections_spatial_map2d_query_point(plane, Vector2::splat(f32::NAN), values.as_mut_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "point must contain only finite values");
        assert_eq!(
            acacia_collections_spatial_map2d_query_point(plane, Vector2::ZERO, values.as_mut_ptr(), -1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
        assert_eq!(
            acacia_collections_bvh_tree3d_query_point(tree, Vector3::splat(f32::NAN), values.as_mut_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "point must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree3d_query_point(tree, Vector3::ZERO, std::ptr::null_mut(), 1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 1");
        assert_eq!(
            acacia_collections_spatial_map3d_query_point(0, Vector3::ZERO, values.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_spatial_map2d_query_point(0, Vector2::ZERO, values.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_bvh_tree3d_query_point(0, Vector3::ZERO, values.as_mut_ptr(), 1),
            0
        );
        assert_eq!(
            acacia_collections_bvh_tree3d_query_point(tree, Vector3::ZERO, values.as_mut_ptr(), 1),
            0
        );
    }
    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_spatial_map2d_dispose(plane);
    acacia_collections_bvh_tree3d_dispose(tree);
}
