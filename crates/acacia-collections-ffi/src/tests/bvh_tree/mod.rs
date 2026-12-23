use super::*;
use acacia_scripting_core::error_buffer::peek_last_error;

fn unit_rect_at(center: Vec2) -> FfiRect {
    FfiRect {
        min: center - Vec2::splat(0.5),
        max: center + Vec2::splat(0.5),
    }
}

fn blank_handle() -> FfiBvhHandle {
    FfiBvhHandle {
        index: 0,
        generation: 0,
    }
}

fn blank_hit() -> FfiRayHit {
    FfiRayHit {
        value: 0,
        distance: -1.0,
    }
}

fn blank_nearest() -> FfiNearestResult2D {
    FfiNearestResult2D {
        value: 0,
        position: Vec2::ZERO,
        distance_sq: -1.0,
    }
}

fn empty_tree() -> u64 {
    // SAFETY: a zero count reads neither pointer.
    unsafe { acacia_collections_bvh_tree2d_build(std::ptr::null(), std::ptr::null(), 0) }
}

#[test]
fn bvh_tree2d_ignores_dead_handles() {
    crate::register();
    let tree = empty_tree();
    assert_ne!(tree, 0, "an empty tree still allocates");
    acacia_collections_bvh_tree2d_dispose(tree);
    for dead in [0, tree] {
        acacia_collections_bvh_tree2d_dispose(dead);
        acacia_collections_bvh_tree2d_clear(dead);
        acacia_collections_bvh_tree2d_rebuild(dead);
        acacia_collections_bvh_tree2d_update(dead, blank_handle(), unit_rect_at(Vec2::ZERO));
        assert_eq!(acacia_collections_bvh_tree2d_len(dead), 0);
        let mut handle = blank_handle();
        assert!(!acacia_collections_bvh_tree2d_insert(
            dead,
            unit_rect_at(Vec2::ZERO),
            1,
            Out::from(&mut handle)
        ));
        let mut value = 0u64;
        assert!(!acacia_collections_bvh_tree2d_remove(
            dead,
            handle,
            Out::from(&mut value)
        ));
        let mut hit = blank_hit();
        assert!(!acacia_collections_bvh_tree2d_raycast(
            dead,
            Vec2::ZERO,
            Vec2::X,
            1.0,
            Out::from(&mut hit)
        ));
        let mut nearest = blank_nearest();
        assert!(!acacia_collections_bvh_tree2d_nearest(
            dead,
            Vec2::ZERO,
            Out::from(&mut nearest)
        ));
        let rects = [unit_rect_at(Vec2::ZERO)];
        let values = [1u64];
        let mut buf = [0u64; 1];
        let mut hits = [blank_hit()];
        // SAFETY: every pointer is a live local of the stated length.
        unsafe {
            assert!(!acacia_collections_bvh_tree2d_insert_batch(
                dead,
                rects.as_ptr(),
                values.as_ptr(),
                1
            ));
            assert_eq!(
                acacia_collections_bvh_tree2d_query_rect(dead, rects[0], buf.as_mut_ptr(), 1),
                0
            );
            assert_eq!(
                acacia_collections_bvh_tree2d_query_circle(dead, Vec2::ZERO, 1.0, buf.as_mut_ptr(), 1),
                0
            );
            assert_eq!(
                acacia_collections_bvh_tree2d_query_point(dead, Vec2::ZERO, buf.as_mut_ptr(), 1),
                0
            );
            assert_eq!(
                acacia_collections_bvh_tree2d_raycast_all(dead, Vec2::ZERO, Vec2::X, 1.0, hits.as_mut_ptr(), 1),
                0
            );
        }
    }
}

#[test]
fn bvh_tree2d_refuses_bad_rects_and_takes_a_batch_whole_or_not_at_all() {
    crate::register();
    let inverted = FfiRect {
        min: Vec2::ONE,
        max: Vec2::ZERO,
    };
    let not_finite = FfiRect {
        min: Vec2::new(f32::NAN, 0.0),
        max: Vec2::ONE,
    };
    let values = [1u64, 2];
    // SAFETY: every pointer is a live local of the stated length, or null with
    // a length the call refuses before reading.
    unsafe {
        let bad = [unit_rect_at(Vec2::ZERO), inverted];
        assert_eq!(acacia_collections_bvh_tree2d_build(bad.as_ptr(), values.as_ptr(), 2), 0);
        assert_eq!(peek_last_error(), "rect min must be <= max componentwise");
        assert_eq!(
            acacia_collections_bvh_tree2d_build(std::ptr::null(), values.as_ptr(), 1),
            0
        );
        assert_eq!(peek_last_error(), "rects: null pointer with length 1");
        assert_eq!(
            acacia_collections_bvh_tree2d_build(bad.as_ptr(), std::ptr::null(), 1),
            0
        );
        assert_eq!(peek_last_error(), "values: null pointer with length 1");
        assert_eq!(
            acacia_collections_bvh_tree2d_build(bad.as_ptr(), values.as_ptr(), -1),
            0
        );
    }

    let tree = empty_tree();
    let mut handle = blank_handle();
    assert!(!acacia_collections_bvh_tree2d_insert(
        tree,
        not_finite,
        1,
        Out::from(&mut handle)
    ));
    assert_eq!(peek_last_error(), "rect bounds must contain only finite values");
    assert!(!acacia_collections_bvh_tree2d_insert(
        tree,
        unit_rect_at(Vec2::ZERO),
        1,
        Out::null()
    ));
    assert_eq!(peek_last_error(), "out_handle: null pointer");
    assert_eq!(acacia_collections_bvh_tree2d_len(tree), 0);
    assert!(acacia_collections_bvh_tree2d_insert(
        tree,
        unit_rect_at(Vec2::ZERO),
        1,
        Out::from(&mut handle)
    ));
    assert!(!acacia_collections_bvh_tree2d_remove(tree, handle, Out::null()));
    assert_eq!(peek_last_error(), "out_value: null pointer");
    acacia_collections_bvh_tree2d_update(tree, handle, inverted);
    let mut buf = [0u64; 2];
    // SAFETY: every pointer is a live local of the stated length, or null with
    // a length the call refuses before reading.
    unsafe {
        assert_eq!(
            acacia_collections_bvh_tree2d_query_rect(tree, unit_rect_at(Vec2::ZERO), buf.as_mut_ptr(), 2),
            1,
            "an update with an inverted rect leaves the element where it was"
        );
        let batch = [unit_rect_at(Vec2::splat(0.25)), inverted];
        assert!(!acacia_collections_bvh_tree2d_insert_batch(
            tree,
            batch.as_ptr(),
            values.as_ptr(),
            2
        ));
        assert!(!acacia_collections_bvh_tree2d_insert_batch(
            tree,
            std::ptr::null(),
            values.as_ptr(),
            1
        ));
        assert_eq!(peek_last_error(), "rects: null pointer with length 1");
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 1);
        let good = [unit_rect_at(Vec2::splat(3.0)), unit_rect_at(Vec2::splat(6.0))];
        assert!(acacia_collections_bvh_tree2d_insert_batch(
            tree,
            good.as_ptr(),
            values.as_ptr(),
            2
        ));
        assert_eq!(acacia_collections_bvh_tree2d_len(tree), 3);
    }
    acacia_collections_bvh_tree2d_dispose(tree);
}

#[test]
fn bvh_tree2d_queries_refuse_bad_input() {
    crate::register();
    let tree = empty_tree();
    let mut handle = blank_handle();
    assert!(acacia_collections_bvh_tree2d_insert(
        tree,
        unit_rect_at(Vec2::ZERO),
        1,
        Out::from(&mut handle)
    ));
    let not_finite = FfiRect {
        min: Vec2::new(0.0, f32::INFINITY),
        max: Vec2::ONE,
    };
    let mut buf = [0u64; 2];
    let mut hits = [blank_hit(); 2];
    // SAFETY: every pointer is a live local of the stated length, or null or
    // misaligned with a length the call refuses before writing.
    unsafe {
        assert_eq!(
            acacia_collections_bvh_tree2d_query_rect(tree, not_finite, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "rect bounds must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree2d_query_rect(tree, unit_rect_at(Vec2::ZERO), buf.as_mut_ptr(), -1),
            0
        );
        assert_eq!(
            acacia_collections_bvh_tree2d_query_circle(tree, Vec2::new(f32::NAN, 0.0), 1.0, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "circle center must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree2d_query_circle(tree, Vec2::ZERO, -1.0, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
        assert_eq!(
            acacia_collections_bvh_tree2d_query_circle(tree, Vec2::ZERO, f32::NAN, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "radius must be finite and non-negative");
        assert_eq!(
            acacia_collections_bvh_tree2d_query_circle(tree, Vec2::ZERO, 1.0, std::ptr::null_mut(), 1),
            0
        );
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 1");
        assert_eq!(
            acacia_collections_bvh_tree2d_query_point(tree, Vec2::NAN, buf.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "point must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree2d_query_point(tree, Vec2::ZERO, std::ptr::null_mut(), 1),
            0
        );
        assert_eq!(
            acacia_collections_bvh_tree2d_raycast_all(tree, Vec2::NAN, Vec2::X, 1.0, hits.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "ray origin must contain only finite values");
        assert_eq!(
            acacia_collections_bvh_tree2d_raycast_all(tree, Vec2::ZERO, Vec2::ZERO, 1.0, hits.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "ray direction must be finite and non-zero");
        assert_eq!(
            acacia_collections_bvh_tree2d_raycast_all(tree, Vec2::ZERO, Vec2::X, f32::INFINITY, hits.as_mut_ptr(), 2),
            0
        );
        assert_eq!(peek_last_error(), "max distance must be finite and positive");
        let misaligned = (hits.as_mut_ptr() as *mut u8).wrapping_add(1) as *mut FfiRayHit;
        assert_eq!(
            acacia_collections_bvh_tree2d_raycast_all(tree, Vec2::ZERO, Vec2::X, 1.0, misaligned, 1),
            0
        );
    }
    let mut hit = blank_hit();
    assert!(!acacia_collections_bvh_tree2d_raycast(
        tree,
        Vec2::ZERO,
        Vec2::X,
        1.0,
        Out::null()
    ));
    assert_eq!(peek_last_error(), "out_hit: null pointer");
    assert!(!acacia_collections_bvh_tree2d_raycast(
        tree,
        Vec2::new(-5.0, 0.0),
        Vec2::ZERO,
        10.0,
        Out::from(&mut hit)
    ));
    assert_eq!(peek_last_error(), "ray direction must be finite and non-zero");
    assert!(!acacia_collections_bvh_tree2d_raycast(
        tree,
        Vec2::new(-5.0, 0.0),
        Vec2::X,
        0.0,
        Out::from(&mut hit)
    ));
    assert_eq!(peek_last_error(), "max distance must be finite and positive");
    assert_eq!(hit.distance, -1.0, "a refused ray writes nothing");
    let mut nearest = blank_nearest();
    assert!(!acacia_collections_bvh_tree2d_nearest(tree, Vec2::ZERO, Out::null()));
    assert_eq!(peek_last_error(), "out_result: null pointer");
    assert!(!acacia_collections_bvh_tree2d_nearest(
        tree,
        Vec2::new(f32::NAN, 0.0),
        Out::from(&mut nearest)
    ));
    assert_eq!(peek_last_error(), "point must contain only finite values");
    assert_eq!(nearest.distance_sq, -1.0, "a refused point writes nothing");
    acacia_collections_bvh_tree2d_dispose(tree);
}
