//! Smoke tests for the `acacia_collections_*` FFI surface.
//!
//! Each test allocates a container through the FFI, exercises a representative
//! method or two, and disposes — verifying that the extern wrappers move data
//! correctly across the boundary and that ownership / disposal is sound.

use acacia_collections_ffi::ffi_types::FfiAabb3D;
use acacia_collections_ffi::ffi_types::FfiBvhHandle;
use acacia_collections_ffi::ffi_types::FfiFrustum;
use acacia_collections_ffi::ffi_types::FfiNearestResult2D;
use acacia_collections_ffi::ffi_types::FfiNearestResult3D;
use acacia_collections_ffi::ffi_types::FfiPlane;
use acacia_collections_ffi::ffi_types::FfiRayHit;
use acacia_collections_ffi::ffi_types::FfiRect;
use acacia_collections_ffi::ffi_types::FfiSpatialHandle;
use acacia_collections_ffi::{
    acacia_collections_bvh_tree2d_build, acacia_collections_bvh_tree2d_clear, acacia_collections_bvh_tree2d_dispose,
    acacia_collections_bvh_tree2d_insert, acacia_collections_bvh_tree2d_insert_batch,
    acacia_collections_bvh_tree2d_len, acacia_collections_bvh_tree2d_nearest,
    acacia_collections_bvh_tree2d_query_circle, acacia_collections_bvh_tree2d_query_point,
    acacia_collections_bvh_tree2d_query_rect, acacia_collections_bvh_tree2d_raycast,
    acacia_collections_bvh_tree2d_raycast_all, acacia_collections_bvh_tree2d_rebuild,
    acacia_collections_bvh_tree2d_remove, acacia_collections_bvh_tree2d_update,
};
use acacia_collections_ffi::{
    acacia_collections_bvh_tree3d_build, acacia_collections_bvh_tree3d_dispose, acacia_collections_bvh_tree3d_insert,
    acacia_collections_bvh_tree3d_insert_batch, acacia_collections_bvh_tree3d_len,
    acacia_collections_bvh_tree3d_query_aabb, acacia_collections_bvh_tree3d_query_sphere,
    acacia_collections_bvh_tree3d_raycast_all, acacia_collections_kd_tree3d_build,
    acacia_collections_kd_tree3d_dispose, acacia_collections_kd_tree3d_k_nearest, acacia_collections_kd_tree3d_len,
    acacia_collections_kd_tree3d_nearest, acacia_collections_spatial_map3d_dispose,
    acacia_collections_spatial_map3d_insert, acacia_collections_spatial_map3d_insert_batch,
    acacia_collections_spatial_map3d_len, acacia_collections_spatial_map3d_new,
    acacia_collections_spatial_map3d_query_aabb, acacia_collections_spatial_map3d_query_frustum,
    acacia_collections_spatial_map3d_query_sphere, acacia_collections_spatial_map3d_remove,
};
use acacia_collections_ffi::{
    acacia_collections_bvh_tree3d_nearest, acacia_collections_bvh_tree3d_query_point,
    acacia_collections_bvh_tree3d_raycast, acacia_collections_spatial_map2d_nearest,
    acacia_collections_spatial_map2d_query_point, acacia_collections_spatial_map2d_raycast,
    acacia_collections_spatial_map3d_nearest, acacia_collections_spatial_map3d_query_point,
    acacia_collections_spatial_map3d_raycast,
};
use acacia_collections_ffi::{
    acacia_collections_kd_tree2d_build, acacia_collections_kd_tree2d_dispose, acacia_collections_kd_tree2d_k_nearest,
    acacia_collections_kd_tree2d_len, acacia_collections_kd_tree2d_nearest, acacia_collections_kd_tree2d_within_radius,
    acacia_collections_spatial_map2d_clear, acacia_collections_spatial_map2d_dispose,
    acacia_collections_spatial_map2d_insert, acacia_collections_spatial_map2d_insert_batch,
    acacia_collections_spatial_map2d_len, acacia_collections_spatial_map2d_new,
    acacia_collections_spatial_map2d_query_circle, acacia_collections_spatial_map2d_query_rect,
    acacia_collections_spatial_map2d_rebuild, acacia_collections_spatial_map2d_remove,
    acacia_collections_spatial_map2d_update,
};
use acacia_core::{Vector2, Vector3};
use acacia_ffi_abi::Out;

fn ffi_aabb(min: Vector3, max: Vector3) -> FfiAabb3D {
    FfiAabb3D { min, max }
}

fn world_bounds() -> FfiAabb3D {
    ffi_aabb(Vector3::splat(-128.0), Vector3::splat(128.0))
}

fn unit_aabb_at(center: Vector3) -> FfiAabb3D {
    ffi_aabb(center - Vector3::splat(0.5), center + Vector3::splat(0.5))
}

fn sorted(mut v: Vec<u64>) -> Vec<u64> {
    v.sort_unstable();
    v
}

fn blank_spatial_handle() -> FfiSpatialHandle {
    FfiSpatialHandle {
        index: 0,
        generation: 0,
    }
}

fn blank_nearest() -> FfiNearestResult3D {
    FfiNearestResult3D {
        value: 0,
        position: Vector3::splat(f32::NAN),
        distance_sq: f32::NAN,
    }
}

// ----- SpatialMap3D ----------------------------------------------------------

#[test]
fn spatial_map_insert_query_remove_round_trip() {
    acacia_collections_ffi::register();
    // SAFETY: `map` is a live handle from `spatial_map_new`, disposed once at
    // the end; every buffer is a live local of the stated length.
    unsafe {
        let map = acacia_collections_spatial_map3d_new(world_bounds(), 8, 4);
        assert_ne!(map, 0);

        // Insert three elements clustered around the origin.
        let inputs: [(FfiAabb3D, u64); 3] = [
            (unit_aabb_at(Vector3::new(0.0, 0.0, 0.0)), 100),
            (unit_aabb_at(Vector3::new(1.0, 0.0, 0.0)), 200),
            (unit_aabb_at(Vector3::new(50.0, 50.0, 50.0)), 300),
        ];
        let mut handles = Vec::new();
        for (aabb, value) in inputs {
            let mut handle = blank_spatial_handle();
            let ok = acacia_collections_spatial_map3d_insert(map, aabb, value, Out::from(&mut handle));
            assert!(ok, "insert should succeed");
            handles.push(handle);
        }
        assert_eq!(acacia_collections_spatial_map3d_len(map), 3);

        // AABB query around the origin should find values 100 and 200, not 300.
        let mut buf = [0u64; 8];
        let n = acacia_collections_spatial_map3d_query_aabb(
            map,
            ffi_aabb(Vector3::splat(-2.0), Vector3::splat(2.0)),
            buf.as_mut_ptr(),
            buf.len() as i32,
        );
        let hits = sorted(buf[..n as usize].to_vec());
        assert_eq!(hits, vec![100, 200], "near-origin query should find 100, 200");

        // Sphere query at (50,50,50) radius 2 should find only 300.
        let mut sphere_buf = [0u64; 8];
        let n_sphere = acacia_collections_spatial_map3d_query_sphere(
            map,
            Vector3::new(50.0, 50.0, 50.0),
            2.0,
            sphere_buf.as_mut_ptr(),
            sphere_buf.len() as i32,
        );
        let sphere_hits = sorted(sphere_buf[..n_sphere as usize].to_vec());
        assert_eq!(sphere_hits, vec![300]);

        // Remove the middle element via FFI and verify the count drops.
        let mut removed = 0_u64;
        let removed_ok = acacia_collections_spatial_map3d_remove(map, handles[1], Out::from(&mut removed));
        assert!(removed_ok);
        assert_eq!(removed, 200);
        assert_eq!(acacia_collections_spatial_map3d_len(map), 2);

        // Second remove with the same handle must report failure (stale).
        let stale_ok = acacia_collections_spatial_map3d_remove(map, handles[1], Out::from(&mut removed));
        assert!(!stale_ok);

        acacia_collections_spatial_map3d_dispose(map);
    }
}

#[test]
fn spatial_map_query_fills_the_buffer_and_counts_every_match() {
    acacia_collections_ffi::register();
    // SAFETY: `map` is a live handle from `spatial_map_new`, disposed once at
    // the end; `buf` is a live local of the stated length.
    unsafe {
        let map = acacia_collections_spatial_map3d_new(world_bounds(), 4, 3);
        for i in 0..6u64 {
            let mut handle = blank_spatial_handle();
            let aabb = unit_aabb_at(Vector3::new(i as f32 * 0.25, 0.0, 0.0));
            assert!(acacia_collections_spatial_map3d_insert(
                map,
                aabb,
                i,
                Out::from(&mut handle)
            ));
        }
        // The buffer holds 3 of the 6 matches: the query fills it and still
        // counts all 6, so the caller sees that 3 did not fit.
        let mut buf = [u64::MAX; 4];
        let big_query = ffi_aabb(Vector3::splat(-100.0), Vector3::splat(100.0));
        let n = acacia_collections_spatial_map3d_query_aabb(map, big_query, buf.as_mut_ptr(), 3);
        assert_eq!(n, 6);
        assert!(buf[..3].iter().all(|value| *value < 6));
        assert_eq!(buf[3], u64::MAX, "nothing is written past the length given");
        // A null buffer of length 0 only counts.
        let count = acacia_collections_spatial_map3d_query_aabb(map, big_query, std::ptr::null_mut(), 0);
        assert_eq!(count, 6);
        acacia_collections_spatial_map3d_dispose(map);
    }
}

// ----- KdTree3D --------------------------------------------------------------

#[test]
fn kd_tree_build_nearest_k_nearest_round_trip() {
    acacia_collections_ffi::register();
    let points = [
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(1.0, 0.0, 0.0),
        Vector3::new(0.0, 1.0, 0.0),
        Vector3::new(0.0, 0.0, 1.0),
        Vector3::new(10.0, 10.0, 10.0),
    ];
    let values: [u64; 5] = [10, 20, 30, 40, 50];

    // SAFETY: `tree` is a live handle from `kd_tree_build`, disposed once at
    // the end; the input and output buffers are live locals of the stated
    // lengths.
    unsafe {
        let tree = acacia_collections_kd_tree3d_build(points.as_ptr(), values.as_ptr(), points.len() as i32);
        assert_ne!(tree, 0);
        assert_eq!(acacia_collections_kd_tree3d_len(tree), 5);

        // Nearest to (0.1, 0.0, 0.0) should be value 10 (the origin).
        let mut single = blank_nearest();
        let ok = acacia_collections_kd_tree3d_nearest(tree, Vector3::new(0.1, 0.0, 0.0), Out::from(&mut single));
        assert!(ok);
        assert_eq!(single.value, 10);
        assert_eq!(single.position, Vector3::ZERO);
        assert!(single.distance_sq < 0.02);

        // K-nearest with k=3 from the origin should return values 10, 20, 30
        // or 40 in some order with 10 first (it's exactly at origin).
        let mut knear_buf = [FfiNearestResult3D {
            value: 0,
            position: Vector3::ZERO,
            distance_sq: 0.0,
        }; 4];
        let count = acacia_collections_kd_tree3d_k_nearest(
            tree,
            Vector3::ZERO,
            3,
            knear_buf.as_mut_ptr(),
            knear_buf.len() as i32,
        );
        assert_eq!(count, 3);
        assert_eq!(knear_buf[0].value, 10);
        // Distances are non-decreasing.
        assert!(knear_buf[0].distance_sq <= knear_buf[1].distance_sq);
        assert!(knear_buf[1].distance_sq <= knear_buf[2].distance_sq);

        // Two of the three nearest fit; the count is still three, and a `k`
        // past the tree counts every point.
        let mut short = [blank_nearest(); 2];
        let count = acacia_collections_kd_tree3d_k_nearest(tree, Vector3::ZERO, 3, short.as_mut_ptr(), 2);
        assert_eq!(count, 3);
        assert_eq!(short[0].value, 10);
        let every = acacia_collections_kd_tree3d_k_nearest(tree, Vector3::ZERO, i32::MAX, std::ptr::null_mut(), 0);
        assert_eq!(every, 5);

        acacia_collections_kd_tree3d_dispose(tree);
    }
}

#[test]
fn kd_tree_nearest_on_empty_returns_false() {
    acacia_collections_ffi::register();
    // SAFETY: `tree` is a live handle from `kd_tree_build`, disposed once.
    unsafe {
        let tree = acacia_collections_kd_tree3d_build(std::ptr::null(), std::ptr::null(), 0);
        assert_ne!(tree, 0);
        let mut single = blank_nearest();
        let ok = acacia_collections_kd_tree3d_nearest(tree, Vector3::ZERO, Out::from(&mut single));
        assert!(!ok);
        acacia_collections_kd_tree3d_dispose(tree);
    }
}

// ----- BvhTree3D -------------------------------------------------------------

#[test]
fn bvh_tree_build_insert_query_raycast_round_trip() {
    acacia_collections_ffi::register();
    // Build with two boxes; insert a third via FFI.
    let aabbs = [
        ffi_aabb(Vector3::new(-1.0, -1.0, 0.0), Vector3::new(1.0, 1.0, 1.0)),
        ffi_aabb(Vector3::new(4.0, -1.0, 0.0), Vector3::new(6.0, 1.0, 1.0)),
    ];
    let values: [u64; 2] = [1, 2];

    // SAFETY: `tree` is a live handle from `bvh_tree_build`, disposed once at
    // the end; the input and output buffers are live locals of the stated
    // lengths.
    unsafe {
        let tree = acacia_collections_bvh_tree3d_build(aabbs.as_ptr(), values.as_ptr(), aabbs.len() as i32);
        assert_ne!(tree, 0);
        assert_eq!(acacia_collections_bvh_tree3d_len(tree), 2);

        // Insert a third box.
        let mut handle = FfiBvhHandle {
            index: 0,
            generation: 0,
        };
        let inserted = acacia_collections_bvh_tree3d_insert(
            tree,
            ffi_aabb(Vector3::new(9.0, -1.0, 0.0), Vector3::new(11.0, 1.0, 1.0)),
            3,
            Out::from(&mut handle),
        );
        assert!(inserted);
        assert_eq!(acacia_collections_bvh_tree3d_len(tree), 3);

        // AABB query covering the second box only.
        let mut buf = [0u64; 8];
        let n = acacia_collections_bvh_tree3d_query_aabb(
            tree,
            ffi_aabb(Vector3::new(4.5, -0.5, 0.25), Vector3::new(5.5, 0.5, 0.75)),
            buf.as_mut_ptr(),
            buf.len() as i32,
        );
        assert_eq!(n, 1);
        assert_eq!(buf[0], 2);

        // Ray from x = -5 along +X at y=0, z=0.5 should hit all three boxes in
        // order: 1, then 2, then 3.
        let mut hits = [FfiRayHit {
            value: 0,
            distance: 0.0,
        }; 8];
        let nhits = acacia_collections_bvh_tree3d_raycast_all(
            tree,
            Vector3::new(-5.0, 0.0, 0.5),
            Vector3::new(1.0, 0.0, 0.0),
            100.0,
            hits.as_mut_ptr(),
            hits.len() as i32,
        );
        assert_eq!(nhits, 3);
        let collected: Vec<u64> = hits[..nhits as usize].iter().map(|h| h.value).collect();
        assert_eq!(collected, vec![1, 2, 3]);
        // Distances must be monotonically non-decreasing.
        for w in hits[..nhits as usize].windows(2) {
            assert!(w[0].distance <= w[1].distance);
        }

        // Room for the nearest hit only: it is the one written, and the
        // count still names all three.
        let mut nearest = [FfiRayHit {
            value: 0,
            distance: 0.0,
        }];
        let count = acacia_collections_bvh_tree3d_raycast_all(
            tree,
            Vector3::new(-5.0, 0.0, 0.5),
            Vector3::UNIT_X,
            100.0,
            nearest.as_mut_ptr(),
            1,
        );
        assert_eq!(count, 3);
        assert_eq!(nearest[0].value, 1);

        acacia_collections_bvh_tree3d_dispose(tree);
    }
}

#[test]
fn a_second_dispose_is_a_no_op() {
    acacia_collections_ffi::register();
    let map = acacia_collections_spatial_map3d_new(world_bounds(), 4, 3);
    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_spatial_map3d_dispose(map);
    acacia_collections_spatial_map3d_dispose(0);
    assert_eq!(acacia_collections_spatial_map3d_len(map), 0);
}

/// Six inward-facing planes bounding the cube of half-extent `r` around `c`.
fn box_frustum(c: Vector3, r: f32) -> FfiFrustum {
    let plane = |normal: Vector3| FfiPlane {
        normal,
        d: r - normal.dot(c),
    };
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
fn spatial_map_insert_batch_then_query_frustum_round_trip() {
    acacia_collections_ffi::register();
    let map = acacia_collections_spatial_map3d_new(world_bounds(), 2, 4);
    let aabbs = [
        unit_aabb_at(Vector3::ZERO),
        unit_aabb_at(Vector3::new(1.0, 1.0, 0.0)),
        unit_aabb_at(Vector3::splat(60.0)),
        unit_aabb_at(Vector3::splat(-60.0)),
    ];
    let values = [1u64, 2, 3, 4];
    let mut buf = [0u64; 8];
    // SAFETY: the arrays hold four items and `buf` eight slots.
    unsafe {
        assert!(acacia_collections_spatial_map3d_insert_batch(
            map,
            aabbs.as_ptr(),
            values.as_ptr(),
            4
        ));
        assert_eq!(acacia_collections_spatial_map3d_len(map), 4);

        let n =
            acacia_collections_spatial_map3d_query_frustum(map, box_frustum(Vector3::ZERO, 3.0), buf.as_mut_ptr(), 8);
        assert_eq!(sorted(buf[..n as usize].to_vec()), vec![1, 2]);
        let far = box_frustum(Vector3::splat(60.0), 2.0);
        assert_eq!(
            acacia_collections_spatial_map3d_query_frustum(map, far, buf.as_mut_ptr(), 8),
            1
        );
        assert_eq!(buf[0], 3);
        let count =
            acacia_collections_spatial_map3d_query_frustum(map, box_frustum(Vector3::ZERO, 100.0), buf.as_mut_ptr(), 1);
        assert_eq!(count, 4);
    }
    acacia_collections_spatial_map3d_dispose(map);
}

#[test]
fn bvh_tree_insert_batch_then_query_sphere_round_trip() {
    acacia_collections_ffi::register();
    // SAFETY: a zero count reads neither pointer.
    let tree = unsafe { acacia_collections_bvh_tree3d_build(std::ptr::null(), std::ptr::null(), 0) };
    let aabbs = [
        unit_aabb_at(Vector3::ZERO),
        unit_aabb_at(Vector3::new(2.0, 0.0, 0.0)),
        unit_aabb_at(Vector3::splat(30.0)),
    ];
    let values = [10u64, 20, 30];
    let mut buf = [0u64; 4];
    // SAFETY: the arrays hold three items and `buf` four slots.
    unsafe {
        assert!(acacia_collections_bvh_tree3d_insert_batch(
            tree,
            aabbs.as_ptr(),
            values.as_ptr(),
            3
        ));
        assert_eq!(acacia_collections_bvh_tree3d_len(tree), 3);

        let n =
            acacia_collections_bvh_tree3d_query_sphere(tree, Vector3::new(1.0, 0.0, 0.0), 0.75, buf.as_mut_ptr(), 4);
        assert_eq!(sorted(buf[..n as usize].to_vec()), vec![10, 20]);
        let n = acacia_collections_bvh_tree3d_query_sphere(tree, Vector3::splat(30.0), 0.1, buf.as_mut_ptr(), 4);
        assert_eq!(n, 1);
        assert_eq!(buf[0], 30);
        let count = acacia_collections_bvh_tree3d_query_sphere(tree, Vector3::ZERO, 100.0, std::ptr::null_mut(), 0);
        assert_eq!(count, 3);
    }
    acacia_collections_bvh_tree3d_dispose(tree);
}

// ----- SpatialMap2D and KdTree2D ---------------------------------------------

fn unit_rect_at(center: Vector2) -> FfiRect {
    FfiRect {
        min: (center - Vector2::splat(0.5)),
        max: (center + Vector2::splat(0.5)),
    }
}

#[test]
fn spatial_map_2d_round_trip_counts_every_match() {
    acacia_collections_ffi::register();
    // SAFETY: `map` is a live handle disposed once at the end; every buffer is
    // a live local of the stated length.
    unsafe {
        let bounds = FfiRect {
            min: Vector2::splat(-64.0),
            max: Vector2::splat(64.0),
        };
        let map = acacia_collections_spatial_map2d_new(bounds, 2, 4);
        assert_ne!(map, 0);

        let mut origin = blank_spatial_handle();
        assert!(acacia_collections_spatial_map2d_insert(
            map,
            unit_rect_at(Vector2::ZERO),
            10,
            Out::from(&mut origin)
        ));
        let rects = [
            unit_rect_at(Vector2::new(0.5, 0.0)),
            unit_rect_at(Vector2::new(30.0, 30.0)),
        ];
        let values = [20u64, 30];
        assert!(acacia_collections_spatial_map2d_insert_batch(
            map,
            rects.as_ptr(),
            values.as_ptr(),
            2
        ));
        assert_eq!(acacia_collections_spatial_map2d_len(map), 3);

        let near_origin = unit_rect_at(Vector2::ZERO);
        let mut buf = [0u64; 2];
        assert_eq!(
            acacia_collections_spatial_map2d_query_rect(map, near_origin, buf.as_mut_ptr(), 1),
            2
        );
        assert!(buf[0] == 10 || buf[0] == 20);
        assert_eq!(buf[1], 0);
        assert_eq!(
            acacia_collections_spatial_map2d_query_rect(map, near_origin, std::ptr::null_mut(), 0),
            2
        );
        let mut circle = [0u64; 4];
        let n = acacia_collections_spatial_map2d_query_circle(map, Vector2::splat(30.0), 1.0, circle.as_mut_ptr(), 4);
        assert_eq!(&circle[..n as usize], &[30]);

        assert!(acacia_collections_spatial_map2d_update(
            map,
            origin,
            unit_rect_at(Vector2::new(-30.0, 0.0))
        ));
        let n =
            acacia_collections_spatial_map2d_query_circle(map, Vector2::new(-30.0, 0.0), 0.25, circle.as_mut_ptr(), 4);
        assert_eq!(&circle[..n as usize], &[10]);

        let mut removed = 0u64;
        assert!(acacia_collections_spatial_map2d_remove(
            map,
            origin,
            Out::from(&mut removed)
        ));
        assert_eq!(removed, 10);
        assert!(!acacia_collections_spatial_map2d_remove(
            map,
            origin,
            Out::from(&mut removed)
        ));
        assert_eq!(acacia_collections_spatial_map2d_len(map), 2);

        acacia_collections_spatial_map2d_rebuild(map);
        assert_eq!(acacia_collections_spatial_map2d_len(map), 2);
        acacia_collections_spatial_map2d_clear(map);
        assert_eq!(acacia_collections_spatial_map2d_len(map), 0);
        acacia_collections_spatial_map2d_dispose(map);
        assert_eq!(acacia_collections_spatial_map2d_len(map), 0);
    }
}

#[test]
fn kd_tree_2d_nearest_k_nearest_and_radius_round_trip() {
    acacia_collections_ffi::register();
    let points = [Vector2::new(0.0, 0.0), Vector2::new(3.0, 0.0), Vector2::new(0.0, 10.0)];
    let values = [1u64, 2, 3];
    // SAFETY: `tree` is a live handle disposed once at the end; every buffer
    // is a live local of the stated length.
    unsafe {
        let tree = acacia_collections_kd_tree2d_build(points.as_ptr(), values.as_ptr(), 3);
        assert_ne!(tree, 0);
        assert_eq!(acacia_collections_kd_tree2d_len(tree), 3);

        let mut nearest = FfiNearestResult2D {
            value: 0,
            position: Vector2::splat(f32::NAN),
            distance_sq: f32::NAN,
        };
        assert!(acacia_collections_kd_tree2d_nearest(
            tree,
            Vector2::new(2.5, 0.0),
            Out::from(&mut nearest)
        ));
        assert_eq!(nearest.value, 2);
        assert_eq!(nearest.position, Vector2::new(3.0, 0.0));
        assert_eq!(nearest.distance_sq, 0.25);

        let mut buf = [nearest; 2];
        assert_eq!(
            acacia_collections_kd_tree2d_k_nearest(tree, Vector2::ZERO, 3, buf.as_mut_ptr(), 2),
            3
        );
        assert_eq!([buf[0].value, buf[1].value], [1, 2]);

        let n = acacia_collections_kd_tree2d_within_radius(tree, Vector2::ZERO, 5.0, buf.as_mut_ptr(), 2);
        assert_eq!(n, 2);
        let mut within = [buf[0].value, buf[1].value];
        within.sort_unstable();
        assert_eq!(within, [1, 2]);

        acacia_collections_kd_tree2d_dispose(tree);
        assert_eq!(acacia_collections_kd_tree2d_len(tree), 0);
    }
}

// ----- Point, first-hit and nearest queries ----------------------------------

#[test]
fn point_first_hit_and_nearest_queries_cross_the_boundary() {
    acacia_collections_ffi::register();
    let blank_hit = FfiRayHit {
        value: 0,
        distance: f32::NAN,
    };
    // SAFETY: every handle is live until its dispose; every buffer is a live
    // local of the stated length.
    unsafe {
        let map = acacia_collections_spatial_map3d_new(world_bounds(), 4, 3);
        let mut handle = blank_spatial_handle();
        assert!(acacia_collections_spatial_map3d_insert(
            map,
            unit_aabb_at(Vector3::new(5.0, 0.0, 0.0)),
            1,
            Out::from(&mut handle)
        ));
        assert!(acacia_collections_spatial_map3d_insert(
            map,
            unit_aabb_at(Vector3::new(9.0, 0.0, 0.0)),
            2,
            Out::from(&mut handle)
        ));
        let mut values = [0u64; 2];
        let n = acacia_collections_spatial_map3d_query_point(map, Vector3::new(9.25, 0.0, 0.0), values.as_mut_ptr(), 2);
        assert_eq!(&values[..n as usize], &[2]);
        let mut hit = blank_hit;
        assert!(acacia_collections_spatial_map3d_raycast(
            map,
            Vector3::ZERO,
            Vector3::UNIT_X,
            20.0,
            Out::from(&mut hit)
        ));
        assert_eq!((hit.value, hit.distance), (1, 4.5));
        assert!(!acacia_collections_spatial_map3d_raycast(
            map,
            Vector3::ZERO,
            Vector3::UNIT_Y,
            20.0,
            Out::from(&mut hit)
        ));
        let mut nearest = blank_nearest();
        assert!(acacia_collections_spatial_map3d_nearest(
            map,
            Vector3::new(12.0, 0.0, 0.0),
            Out::from(&mut nearest)
        ));
        assert_eq!(
            (nearest.value, nearest.position, nearest.distance_sq),
            (2, Vector3::new(9.5, 0.0, 0.0), 6.25)
        );
        acacia_collections_spatial_map3d_dispose(map);

        let bounds = FfiRect {
            min: Vector2::splat(-64.0),
            max: Vector2::splat(64.0),
        };
        let plane = acacia_collections_spatial_map2d_new(bounds, 4, 3);
        assert!(acacia_collections_spatial_map2d_insert(
            plane,
            unit_rect_at(Vector2::new(0.0, 5.0)),
            3,
            Out::from(&mut handle)
        ));
        let n = acacia_collections_spatial_map2d_query_point(plane, Vector2::new(0.0, 5.5), values.as_mut_ptr(), 2);
        assert_eq!(&values[..n as usize], &[3]);
        assert!(acacia_collections_spatial_map2d_raycast(
            plane,
            Vector2::ZERO,
            Vector2::new(0.0, 2.0),
            10.0,
            Out::from(&mut hit)
        ));
        assert_eq!((hit.value, hit.distance), (3, 4.5));
        let mut nearest_2d = FfiNearestResult2D {
            value: 0,
            position: Vector2::splat(f32::NAN),
            distance_sq: f32::NAN,
        };
        assert!(acacia_collections_spatial_map2d_nearest(
            plane,
            Vector2::new(3.0, 5.0),
            Out::from(&mut nearest_2d)
        ));
        assert_eq!(
            (nearest_2d.value, nearest_2d.position, nearest_2d.distance_sq),
            (3, Vector2::new(0.5, 5.0), 6.25)
        );
        acacia_collections_spatial_map2d_dispose(plane);

        let aabbs = [
            unit_aabb_at(Vector3::new(5.0, 0.0, 0.0)),
            unit_aabb_at(Vector3::new(9.0, 0.0, 0.0)),
        ];
        let ids = [1u64, 2];
        let tree = acacia_collections_bvh_tree3d_build(aabbs.as_ptr(), ids.as_ptr(), 2);
        let n = acacia_collections_bvh_tree3d_query_point(tree, Vector3::new(4.75, 0.0, 0.0), values.as_mut_ptr(), 2);
        assert_eq!(&values[..n as usize], &[1]);
        assert!(acacia_collections_bvh_tree3d_raycast(
            tree,
            Vector3::new(20.0, 0.0, 0.0),
            -Vector3::UNIT_X,
            20.0,
            Out::from(&mut hit)
        ));
        assert_eq!((hit.value, hit.distance), (2, 10.5));
        assert!(acacia_collections_bvh_tree3d_nearest(
            tree,
            Vector3::new(5.0, 3.0, 0.0),
            Out::from(&mut nearest)
        ));
        assert_eq!(
            (nearest.value, nearest.position, nearest.distance_sq),
            (1, Vector3::new(5.0, 0.5, 0.0), 6.25)
        );
        acacia_collections_bvh_tree3d_dispose(tree);
    }
}

// ----- BvhTree2D --------------------------------------------------------------

#[test]
fn bvh_tree_2d_round_trip_counts_every_match() {
    acacia_collections_ffi::register();
    let rects = [
        FfiRect {
            min: Vector2::new(-1.0, -1.0),
            max: Vector2::new(1.0, 1.0),
        },
        FfiRect {
            min: Vector2::new(4.0, -1.0),
            max: Vector2::new(6.0, 1.0),
        },
    ];
    let values: [u64; 2] = [1, 2];
    // SAFETY: `tree` is a live handle disposed once at the end; every buffer is
    // a live local of the stated length, or null with a length of 0.
    unsafe {
        let tree = acacia_collections_bvh_tree2d_build(rects.as_ptr(), values.as_ptr(), rects.len() as i32);
        assert_ne!(tree, 0);
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 2);

        let mut handle = FfiBvhHandle {
            index: 0,
            generation: 0,
        };
        let third = FfiRect {
            min: Vector2::new(9.0, -1.0),
            max: Vector2::new(11.0, 1.0),
        };
        assert!(acacia_collections_bvh_tree2d_insert(
            tree,
            third,
            3,
            Out::from(&mut handle)
        ));
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 3);

        let mut buf = [0u64; 4];
        let n =
            acacia_collections_bvh_tree2d_query_rect(tree, unit_rect_at(Vector2::new(5.0, 0.0)), buf.as_mut_ptr(), 4);
        assert_eq!((n, buf[0]), (1, 2));
        let n = acacia_collections_bvh_tree2d_query_circle(tree, Vector2::new(2.5, 0.0), 1.6, buf.as_mut_ptr(), 4);
        assert_eq!(sorted(buf[..n as usize].to_vec()), vec![1, 2]);
        let count = acacia_collections_bvh_tree2d_query_circle(tree, Vector2::ZERO, 100.0, std::ptr::null_mut(), 0);
        assert_eq!(count, 3, "an empty buffer still counts every match");
        let n = acacia_collections_bvh_tree2d_query_point(tree, Vector2::new(10.0, 1.0), buf.as_mut_ptr(), 4);
        assert_eq!((n, buf[0]), (1, 3));

        let mut hits = [FfiRayHit {
            value: 0,
            distance: 0.0,
        }; 4];
        let n = acacia_collections_bvh_tree2d_raycast_all(
            tree,
            Vector2::new(-5.0, 0.0),
            Vector2::UNIT_X,
            100.0,
            hits.as_mut_ptr(),
            4,
        );
        assert_eq!(n, 3);
        let found: Vec<(u64, f32)> = hits[..3].iter().map(|h| (h.value, h.distance)).collect();
        assert_eq!(found, vec![(1, 4.0), (2, 9.0), (3, 14.0)]);
        let count = acacia_collections_bvh_tree2d_raycast_all(
            tree,
            Vector2::new(-5.0, 0.0),
            Vector2::UNIT_X,
            100.0,
            hits.as_mut_ptr(),
            1,
        );
        assert_eq!((count, hits[0].value), (3, 1), "a short buffer holds the nearest hit");
        let mut first = FfiRayHit {
            value: 0,
            distance: 0.0,
        };
        assert!(acacia_collections_bvh_tree2d_raycast(
            tree,
            Vector2::new(20.0, 0.0),
            -Vector2::UNIT_X,
            100.0,
            Out::from(&mut first)
        ));
        assert_eq!((first.value, first.distance), (3, 9.0));
        assert!(!acacia_collections_bvh_tree2d_raycast(
            tree,
            Vector2::new(20.0, 5.0),
            Vector2::UNIT_X,
            100.0,
            Out::from(&mut first)
        ));

        let mut nearest = FfiNearestResult2D {
            value: 0,
            position: Vector2::ZERO,
            distance_sq: 0.0,
        };
        assert!(acacia_collections_bvh_tree2d_nearest(
            tree,
            Vector2::new(8.0, 3.0),
            Out::from(&mut nearest)
        ));
        assert_eq!(
            (nearest.value, nearest.position, nearest.distance_sq),
            (3, Vector2::new(9.0, 1.0), 5.0)
        );

        assert!(acacia_collections_bvh_tree2d_update(
            tree,
            handle,
            unit_rect_at(Vector2::new(0.0, 20.0))
        ));
        let n = acacia_collections_bvh_tree2d_query_point(tree, Vector2::new(0.0, 20.0), buf.as_mut_ptr(), 4);
        assert_eq!((n, buf[0]), (1, 3));
        let mut removed = 0u64;
        assert!(acacia_collections_bvh_tree2d_remove(
            tree,
            handle,
            Out::from(&mut removed)
        ));
        assert_eq!(removed, 3);
        assert!(!acacia_collections_bvh_tree2d_remove(
            tree,
            handle,
            Out::from(&mut removed)
        ));
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 2);

        let batch = [unit_rect_at(Vector2::splat(30.0)), unit_rect_at(Vector2::splat(31.0))];
        let batch_values = [4u64, 5];
        assert!(acacia_collections_bvh_tree2d_insert_batch(
            tree,
            batch.as_ptr(),
            batch_values.as_ptr(),
            2
        ));
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 4);
        acacia_collections_bvh_tree2d_rebuild(tree);
        let n = acacia_collections_bvh_tree2d_query_circle(tree, Vector2::splat(30.5), 0.1, buf.as_mut_ptr(), 4);
        assert_eq!(sorted(buf[..n as usize].to_vec()), vec![4, 5]);
        acacia_collections_bvh_tree2d_clear(tree);
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 0);
        assert!(!acacia_collections_bvh_tree2d_nearest(
            tree,
            Vector2::ZERO,
            Out::from(&mut nearest)
        ));

        acacia_collections_bvh_tree2d_dispose(tree);
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 0);
    }
}
