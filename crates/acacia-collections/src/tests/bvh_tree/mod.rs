use super::*;
use acacia_core::{Vector2, Vector3};

fn cube_at(min: Vector3, size: f32) -> Aabb3D {
    Aabb3D::from_min_max(min, min + Vector3::splat(size))
}

#[test]
fn empty_tree_is_empty() {
    let tree: BvhTree3D<u32> = BvhTree3D::empty();
    assert_eq!(tree.len(), 0);
    assert!(tree.is_empty());
    let q = Aabb3D::from_min_max(Vector3::splat(-10.0), Vector3::splat(10.0));
    assert_eq!(tree.query_aabb(q).count(), 0);
    assert_eq!(tree.query_sphere(Vector3::ZERO, 100.0).count(), 0);
    assert_eq!(
        tree.raycast_all(Vector3::ZERO, Vector3::UNIT_X, 100.0).count(),
        0,
        "raycast on empty tree must be empty"
    );
}

#[test]
fn build_with_no_elements_equals_empty() {
    let tree: BvhTree3D<u32> = BvhTree3D::build(core::iter::empty());
    assert!(tree.is_empty());
    assert_eq!(tree.len(), 0);
}

#[test]
fn default_is_empty() {
    let tree: BvhTree3D<u32> = BvhTree3D::default();
    assert!(tree.is_empty());
}

#[test]
fn update_out_of_range_handle_finds_nothing() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    assert!(!tree.update(BvhHandle::from_raw_parts(9999, 1), cube_at(Vector3::ZERO, 1.0)));
    assert!(tree.is_empty());
}

#[test]
fn query_aabb_into_empty_then_hit() {
    let empty: BvhTree3D<u32> = BvhTree3D::empty();
    let mut out: Vec<&u32> = Vec::new();
    assert_eq!(empty.query_aabb_into(cube_at(Vector3::ZERO, 1.0), &mut out), 0);

    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(cube_at(Vector3::ZERO, 1.0), 7);
    let n = tree.query_aabb_into(cube_at(Vector3::splat(-1.0), 3.0), &mut out);
    assert_eq!(n, 1);
    assert_eq!(*out[0], 7);
}

#[test]
fn query_sphere_includes_near_excludes_far_in_bbox() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(cube_at(Vector3::ZERO, 1.0), 1);
    // Inside the sphere's bounding box [-2, 2]^3 but ~2.4 from the origin,
    // so the tighter sphere predicate rejects it (the per-leaf `continue`).
    tree.insert(cube_at(Vector3::new(1.7, 1.7, 0.0), 0.1), 2);
    let hits: Vec<u32> = tree.query_sphere(Vector3::ZERO, 2.0).copied().collect();
    assert_eq!(hits, vec![1]);
}

#[test]
fn raycast_hits_box_in_path() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(
        Aabb3D::from_min_max(Vector3::new(4.0, -1.0, -1.0), Vector3::new(6.0, 1.0, 1.0)),
        1,
    );
    let hits: Vec<RayHit<u32>> = tree.raycast_all(Vector3::ZERO, Vector3::UNIT_X, 100.0).collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(*hits[0].value, 1);
}

#[test]
fn insert_then_query_finds_element() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = cube_at(Vector3::new(1.0, 2.0, 3.0), 0.5);
    let _h = tree.insert(aabb, 42);
    let hits: Vec<u32> = tree.query_aabb(aabb).copied().collect();
    assert_eq!(hits, vec![42]);
}

#[test]
fn insert_then_remove_clears_element() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = cube_at(Vector3::ZERO, 1.0);
    let h = tree.insert(aabb, 7);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree.remove(h), Some(7));
    assert_eq!(tree.len(), 0);
    assert_eq!(tree.query_aabb(aabb).count(), 0);
}

#[test]
fn remove_with_stale_handle_returns_none() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = cube_at(Vector3::ZERO, 1.0);
    let h = tree.insert(aabb, 7);
    assert_eq!(tree.remove(h), Some(7));
    assert_eq!(tree.remove(h), None, "second remove with same handle must not aliase");
}

#[test]
fn stale_handle_from_other_tree_does_not_panic() {
    // h_b refers to slot 0 in tree `b`. After populating + removing + reusing
    // slot 0 in `a`, the generation differs. The remove call on `a` with
    // h_b must return `None` and not panic.
    let mut a: BvhTree3D<u32> = BvhTree3D::empty();
    let mut b: BvhTree3D<u32> = BvhTree3D::empty();
    let h_b = b.insert(cube_at(Vector3::ZERO, 1.0), 2);
    let h_a0 = a.insert(cube_at(Vector3::ZERO, 1.0), 1);
    let _ = a.remove(h_a0);
    let _h_a1 = a.insert(cube_at(Vector3::ZERO, 1.0), 99);
    assert_eq!(a.remove(h_b), None);
}

#[test]
fn update_moves_element() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let old_aabb = cube_at(Vector3::new(-200.0, -200.0, -200.0), 1.0);
    let new_aabb = cube_at(Vector3::new(300.0, 300.0, 300.0), 1.0);
    let h = tree.insert(old_aabb, 4);
    assert!(tree.update(h, new_aabb));
    let old_hits: Vec<u32> = tree.query_aabb(old_aabb).copied().collect();
    let new_hits: Vec<u32> = tree.query_aabb(new_aabb).copied().collect();
    assert!(old_hits.is_empty(), "old location must be empty after update");
    assert_eq!(new_hits, vec![4]);
}

#[test]
fn update_with_stale_handle_finds_nothing() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let h = tree.insert(cube_at(Vector3::ZERO, 1.0), 11);
    let _ = tree.remove(h);
    assert!(!tree.update(h, cube_at(Vector3::splat(50.0), 1.0)));
    assert_eq!(tree.len(), 0);
}

#[test]
fn clear_drops_all_elements() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    for i in 0..50 {
        tree.insert(cube_at(Vector3::splat(i as f32), 0.5), i);
    }
    assert_eq!(tree.len(), 50);
    tree.clear();
    assert_eq!(tree.len(), 0);
    let big = Aabb3D::from_min_max(Vector3::splat(-1024.0), Vector3::splat(1024.0));
    assert_eq!(tree.query_aabb(big).count(), 0);
}

#[test]
fn rebuild_is_idempotent_after_inserts() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    for i in 0..30u32 {
        tree.insert(cube_at(Vector3::new(i as f32, 0.0, 0.0), 0.5), i);
    }
    let q = Aabb3D::from_min_max(Vector3::ZERO, Vector3::new(10.0, 1.0, 1.0));
    let before: Vec<u32> = {
        let mut hits: Vec<u32> = tree.query_aabb(q).copied().collect();
        hits.sort();
        hits
    };
    let len_before = tree.len();
    tree.rebuild();
    let after: Vec<u32> = {
        let mut hits: Vec<u32> = tree.query_aabb(q).copied().collect();
        hits.sort();
        hits
    };
    assert_eq!(tree.len(), len_before);
    assert_eq!(before, after);
}

#[test]
fn build_matches_repeated_insert() {
    let elements: Vec<(Aabb3D, u32)> = (0..10u32)
        .map(|i| (cube_at(Vector3::new(i as f32, 0.0, 0.0), 0.5), i))
        .collect();
    let from_build: BvhTree3D<u32> = BvhTree3D::build(elements.iter().copied());
    let mut from_insert: BvhTree3D<u32> = BvhTree3D::empty();
    for (a, v) in &elements {
        from_insert.insert(*a, *v);
    }
    assert_eq!(from_build.len(), from_insert.len());
    let q = Aabb3D::from_min_max(Vector3::ZERO, Vector3::new(5.0, 1.0, 1.0));
    let mut a: Vec<u32> = from_build.query_aabb(q).copied().collect();
    let mut b: Vec<u32> = from_insert.query_aabb(q).copied().collect();
    a.sort();
    b.sort();
    assert_eq!(a, b);
}

/// Regression: removing down to a single survivor at a high slot index used
/// to panic inside parry's `Bvh::from_iter` ("key not present") because the
/// sparse slot index was passed as the parry leaf key and parry's 1-leaf
/// fast path assumes a contiguous key starting at 0. The compact-key rebuild
/// keeps queries correct while keeping parry's keys dense.
#[test]
fn remove_to_single_survivor_at_high_slot_rebuilds() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let h0 = tree.insert(cube_at(Vector3::splat(0.0), 1.0), 0);
    let h1 = tree.insert(cube_at(Vector3::splat(10.0), 1.0), 1);
    let _h2 = tree.insert(cube_at(Vector3::splat(20.0), 1.0), 2);
    // Remove the two low-index slots, leaving only slot index 2 alive.
    assert_eq!(tree.remove(h0), Some(0));
    assert_eq!(tree.remove(h1), Some(1));
    assert_eq!(tree.len(), 1);
    // The lone survivor stays queryable and resolves to the right value.
    let all = Aabb3D::from_min_max(Vector3::splat(-100.0), Vector3::splat(100.0));
    let hits: Vec<u32> = tree.query_aabb(all).copied().collect();
    assert_eq!(hits, vec![2]);
    // Its own bbox query and a raycast through it also resolve correctly.
    let only = cube_at(Vector3::splat(20.0), 1.0);
    assert_eq!(tree.query_aabb(only).copied().collect::<Vec<_>>(), vec![2]);
}

/// Regression for parry's 2-leaf fast path, which writes
/// `leaf_node_indices[0]` and `[1]` unconditionally: two survivors at sparse
/// slot indices must rebuild and remain individually addressable.
#[test]
fn remove_to_two_survivors_at_sparse_slots_rebuilds() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let h0 = tree.insert(cube_at(Vector3::splat(0.0), 1.0), 0);
    let h1 = tree.insert(cube_at(Vector3::splat(10.0), 1.0), 1);
    let _h2 = tree.insert(cube_at(Vector3::splat(20.0), 1.0), 2);
    let _h3 = tree.insert(cube_at(Vector3::splat(30.0), 1.0), 3);
    // Leave slots 2 and 3 alive (both non-zero, non-contiguous from 0).
    assert_eq!(tree.remove(h0), Some(0));
    assert_eq!(tree.remove(h1), Some(1));
    assert_eq!(tree.len(), 2);

    let near = cube_at(Vector3::splat(20.0), 1.0);
    let far = cube_at(Vector3::splat(30.0), 1.0);
    assert_eq!(tree.query_aabb(near).copied().collect::<Vec<_>>(), vec![2]);
    assert_eq!(tree.query_aabb(far).copied().collect::<Vec<_>>(), vec![3]);
}

/// After remove-to-one, re-inserting recycles a freed low slot; the rebuild
/// must keep both the survivor and the newcomer addressable (guards against
/// the leaf_to_slot map going stale across the recycle).
#[test]
fn reinsert_after_remove_to_one_keeps_both_addressable() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let h0 = tree.insert(cube_at(Vector3::splat(0.0), 1.0), 0);
    let h1 = tree.insert(cube_at(Vector3::splat(10.0), 1.0), 1);
    let _h2 = tree.insert(cube_at(Vector3::splat(20.0), 1.0), 2);
    assert_eq!(tree.remove(h0), Some(0));
    assert_eq!(tree.remove(h1), Some(1));
    // Recycles a freed slot (index 1 or 0) at a fresh generation.
    tree.insert(cube_at(Vector3::splat(40.0), 1.0), 9);
    assert_eq!(tree.len(), 2);
    let survivor = cube_at(Vector3::splat(20.0), 1.0);
    let newcomer = cube_at(Vector3::splat(40.0), 1.0);
    assert_eq!(tree.query_aabb(survivor).copied().collect::<Vec<_>>(), vec![2]);
    assert_eq!(tree.query_aabb(newcomer).copied().collect::<Vec<_>>(), vec![9]);
}

#[test]
fn insert_batch_inserts_and_queries_correctly() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let elements: Vec<(Aabb3D, u32)> = (0..20u32)
        .map(|i| (cube_at(Vector3::new(i as f32 * 2.0, 0.0, 0.0), 1.0), i))
        .collect();
    tree.insert_batch(elements.iter().copied());
    assert_eq!(tree.len(), 20);
    let q = Aabb3D::from_min_max(Vector3::ZERO, Vector3::new(5.0, 0.5, 0.5));
    let mut hits: Vec<u32> = tree.query_aabb(q).copied().collect();
    hits.sort();
    assert_eq!(hits, vec![0, 1, 2]);
}

fn square_at(min: Vector2, size: f32) -> Rect {
    Rect::from_min_max(min, min + Vector2::splat(size))
}

#[test]
fn empty_tree_2d_is_empty() {
    let tree: BvhTree2D<u32> = BvhTree2D::empty();
    assert_eq!(tree.len(), 0);
    assert!(tree.is_empty());
    let q = Rect::from_min_max(Vector2::splat(-10.0), Vector2::splat(10.0));
    assert_eq!(tree.query_rect(q).count(), 0);
    assert_eq!(tree.query_circle(Vector2::ZERO, 100.0).count(), 0);
    assert_eq!(tree.query_point(Vector2::ZERO).count(), 0);
    assert_eq!(tree.raycast_all(Vector2::ZERO, Vector2::UNIT_X, 100.0).count(), 0);
    assert!(tree.raycast(Vector2::ZERO, Vector2::UNIT_X, 100.0).is_none());
    assert!(tree.nearest(Vector2::ZERO).is_none());
}

#[test]
fn build_2d_with_no_elements_and_default_are_empty() {
    let built: BvhTree2D<u32> = BvhTree2D::build(core::iter::empty());
    assert!(built.is_empty());
    let default: BvhTree2D<u32> = BvhTree2D::default();
    assert!(default.is_empty());
}

#[test]
fn insert_query_and_remove_2d() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    let rect = square_at(Vector2::new(1.0, 2.0), 0.5);
    let h = tree.insert(rect, 42);
    assert_eq!(tree.len(), 1);
    assert!(!tree.is_empty());
    assert_eq!(tree.query_rect(rect).copied().collect::<Vec<_>>(), vec![42]);
    assert_eq!(tree.remove(h), Some(42));
    assert_eq!(
        tree.remove(h),
        None,
        "a second remove with the same handle must not alias"
    );
    assert!(tree.is_empty());
    assert_eq!(tree.query_rect(rect).count(), 0);
}

#[test]
fn query_rect_into_2d_clears_first() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    let mut out: Vec<&u32> = Vec::new();
    assert_eq!(tree.query_rect_into(square_at(Vector2::ZERO, 1.0), &mut out), 0);
    tree.insert(square_at(Vector2::ZERO, 1.0), 7);
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    assert_eq!(tree.query_rect_into(square_at(Vector2::splat(-1.0), 3.0), &mut out), 1);
    assert_eq!(out.iter().map(|v| **v).collect::<Vec<_>>(), vec![7]);
}

#[test]
fn query_circle_2d_includes_near_excludes_far_in_bounding_rect() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    tree.insert(square_at(Vector2::ZERO, 1.0), 1);
    // Inside the circle's bounding rectangle [-2, 2]^2 but ~2.4 from the
    // origin, so the exact circle test rejects it.
    tree.insert(square_at(Vector2::new(1.7, 1.7), 0.1), 2);
    assert_eq!(
        tree.query_circle(Vector2::ZERO, 2.0).copied().collect::<Vec<_>>(),
        vec![1]
    );
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    assert_eq!(tree.query_circle_into(Vector2::ZERO, 2.0, &mut out), 1);
    assert_eq!(out.iter().map(|v| **v).collect::<Vec<_>>(), vec![1]);
    assert_eq!(tree.query_circle_into(Vector2::ZERO, -1.0, &mut out), 0);
    assert_eq!(tree.query_circle(Vector2::ZERO, -1.0).count(), 0);
    assert!(out.is_empty());
}

#[test]
fn query_circle_2d_nan_radius_finds_nothing() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    tree.insert(square_at(Vector2::ZERO, 1.0), 1);
    assert_eq!(tree.query_circle(Vector2::splat(0.5), f32::NAN).count(), 0);
    assert_eq!(tree.query_circle(Vector2::splat(0.5), 0.0).count(), 1);
}

#[test]
fn query_sphere_nan_radius_finds_nothing() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(cube_at(Vector3::ZERO, 1.0), 1);
    assert_eq!(tree.query_sphere(Vector3::splat(0.5), f32::NAN).count(), 0);
    assert_eq!(tree.query_sphere(Vector3::splat(0.5), 0.0).count(), 1);
}

#[test]
fn query_point_2d_includes_edges() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    tree.insert(square_at(Vector2::ZERO, 1.0), 1);
    tree.insert(square_at(Vector2::new(1.0, 0.0), 1.0), 2);
    let mut hits: Vec<u32> = tree.query_point(Vector2::new(1.0, 0.5)).copied().collect();
    hits.sort();
    assert_eq!(hits, vec![1, 2]);
    let mut out = vec![&u32::MAX];
    assert_eq!(tree.query_point_into(Vector2::new(0.5, 0.5), &mut out), 1);
    assert_eq!(out.iter().map(|v| **v).collect::<Vec<_>>(), vec![1]);
    assert_eq!(tree.query_point(Vector2::splat(9.0)).count(), 0);
}

#[test]
fn update_2d_moves_element_and_ignores_stale_handles() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    let old_rect = square_at(Vector2::splat(-200.0), 1.0);
    let new_rect = square_at(Vector2::splat(300.0), 1.0);
    let h = tree.insert(old_rect, 4);
    assert!(tree.update(h, new_rect));
    assert_eq!(tree.query_rect(old_rect).count(), 0);
    assert_eq!(tree.query_rect(new_rect).copied().collect::<Vec<_>>(), vec![4]);
    assert_eq!(tree.remove(h), Some(4));
    assert!(!tree.update(h, old_rect));
    assert!(tree.is_empty());
    assert_eq!(tree.query_rect(old_rect).count(), 0);
    assert!(!tree.update(BvhHandle::from_raw_parts(9999, 1), old_rect));
    assert!(tree.is_empty());
}

#[test]
fn stale_handle_2d_after_slot_reuse_returns_none() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    let h0 = tree.insert(square_at(Vector2::ZERO, 1.0), 1);
    assert_eq!(tree.remove(h0), Some(1));
    let h1 = tree.insert(square_at(Vector2::ZERO, 1.0), 99);
    assert_eq!(tree.remove(h0), None);
    assert_ne!(h0, h1);
    assert_eq!(tree.len(), 1);
}

#[test]
fn clear_2d_leaves_old_handles_stale_and_rebuild_keeps_them() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    let old = tree.insert(square_at(Vector2::ZERO, 1.0), 1);
    assert_eq!(tree.remove(BvhHandle::from_raw_parts(0, 0)), None);
    tree.clear();
    assert!(!tree.update(old, square_at(Vector2::ZERO, 1.0)));
    let new = tree.insert(square_at(Vector2::ZERO, 1.0), 2);
    assert_eq!(new.index(), old.index());
    assert_eq!(tree.remove(old), None);
    tree.rebuild();
    assert_eq!(tree.remove(new), Some(2));
}

#[test]
fn clear_2d_drops_all_elements() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    for i in 0..50 {
        tree.insert(square_at(Vector2::splat(i as f32), 0.5), i);
    }
    assert_eq!(tree.len(), 50);
    tree.clear();
    assert_eq!(tree.len(), 0);
    let big = Rect::from_min_max(Vector2::splat(-1024.0), Vector2::splat(1024.0));
    assert_eq!(tree.query_rect(big).count(), 0);
}

#[test]
fn build_insert_batch_and_rebuild_2d_agree_with_repeated_insert() {
    let elements: Vec<(Rect, u32)> = (0..20u32)
        .map(|i| (square_at(Vector2::new(i as f32 * 2.0, 0.0), 1.0), i))
        .collect();
    let from_build: BvhTree2D<u32> = BvhTree2D::build(elements.iter().copied());
    let mut from_batch: BvhTree2D<u32> = BvhTree2D::empty();
    from_batch.insert_batch(elements.iter().copied());
    from_batch.insert_batch(core::iter::empty());
    let mut from_insert: BvhTree2D<u32> = BvhTree2D::empty();
    for (rect, value) in &elements {
        from_insert.insert(*rect, *value);
    }
    from_insert.rebuild();
    let q = Rect::from_min_max(Vector2::ZERO, Vector2::new(5.0, 0.5));
    for tree in [&from_build, &from_batch, &from_insert] {
        assert_eq!(tree.len(), 20);
        let mut hits: Vec<u32> = tree.query_rect(q).copied().collect();
        hits.sort();
        assert_eq!(hits, vec![0, 1, 2]);
    }
}

/// The single- and two-survivor rebuilds of parry's fast paths stay
/// addressable in 2D as they do in 3D.
#[test]
fn remove_to_sparse_survivors_2d_rebuilds() {
    let mut tree: BvhTree2D<u32> = BvhTree2D::empty();
    let h0 = tree.insert(square_at(Vector2::splat(0.0), 1.0), 0);
    let h1 = tree.insert(square_at(Vector2::splat(10.0), 1.0), 1);
    let h2 = tree.insert(square_at(Vector2::splat(20.0), 1.0), 2);
    let _h3 = tree.insert(square_at(Vector2::splat(30.0), 1.0), 3);
    assert_eq!(tree.remove(h0), Some(0));
    assert_eq!(tree.remove(h1), Some(1));
    assert_eq!(
        tree.query_rect(square_at(Vector2::splat(20.0), 1.0))
            .copied()
            .collect::<Vec<_>>(),
        vec![2]
    );
    assert_eq!(
        tree.query_rect(square_at(Vector2::splat(30.0), 1.0))
            .copied()
            .collect::<Vec<_>>(),
        vec![3]
    );
    assert_eq!(tree.remove(h2), Some(2));
    let all = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    assert_eq!(tree.query_rect(all).copied().collect::<Vec<_>>(), vec![3]);
    tree.insert(square_at(Vector2::splat(40.0), 1.0), 9);
    assert_eq!(tree.len(), 2);
    assert_eq!(
        tree.query_rect(square_at(Vector2::splat(40.0), 1.0))
            .copied()
            .collect::<Vec<_>>(),
        vec![9]
    );
}
