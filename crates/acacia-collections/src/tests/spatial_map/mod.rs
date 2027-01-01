use super::*;
use acacia_core::engine::{ToGlam, rect_between};
use acacia_core::{Vector2, Vector3};

fn leaf_size(elements: u32) -> NonZeroU32 {
    NonZeroU32::new(elements).expect("a leaf holds an element")
}

fn cube_at(min: Vector3, size: f32) -> Aabb3D {
    Aabb3D::from_min_max(min, min + Vector3::splat(size))
}

#[test]
fn empty_map_is_empty() {
    let map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    assert_eq!(map.len(), 0);
    assert!(map.is_empty());
    let q = Aabb3D::from_min_max(Vector3::splat(-10.0), Vector3::splat(10.0));
    assert_eq!(map.query_aabb(q).count(), 0);
    assert_eq!(map.query_sphere(Vector3::ZERO, 100.0).count(), 0);
}

#[test]
fn insert_then_query_finds_element() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::new(1.0, 2.0, 3.0), 0.5);
    let _h = map.insert(aabb, 42);
    let mut hits: Vec<u32> = map.query_aabb(aabb).copied().collect();
    hits.sort();
    assert_eq!(hits, vec![42]);
}

#[test]
fn insert_then_remove_clears_element() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::ZERO, 1.0);
    let h = map.insert(aabb, 7);
    assert_eq!(map.len(), 1);
    assert_eq!(map.remove(h), Some(7));
    assert_eq!(map.len(), 0);
    assert_eq!(map.query_aabb(aabb).count(), 0);
}

#[test]
fn remove_with_stale_handle_returns_none() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::ZERO, 1.0);
    let h = map.insert(aabb, 7);
    assert_eq!(map.remove(h), Some(7));
    assert_eq!(map.remove(h), None);
}

#[test]
fn remove_with_handle_from_other_map_returns_none() {
    // Two distinct maps. After inserting+removing in `a`, slot 0 in `a`
    // has generation 1. A handle issued by `b` (slot 0, generation 0)
    // refers to a slot index that exists in `a` but with a different
    // generation — `a.remove(h_b)` must return `None`.
    let mut a: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let mut b: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let h_b = b.insert(cube_at(Vector3::ZERO, 1.0), 2);
    let h_a0 = a.insert(cube_at(Vector3::ZERO, 1.0), 1);
    let _ = a.remove(h_a0);
    let _h_a1 = a.insert(cube_at(Vector3::ZERO, 1.0), 99);
    assert_eq!(a.remove(h_b), None);
}

#[test]
fn insert_out_of_bounds_stores_in_root() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::splat(10_000.0), 5.0);
    let _h = map.insert(aabb, 13);
    assert_eq!(map.len(), 1);
    let hits: Vec<u32> = map.query_aabb(aabb).copied().collect();
    assert_eq!(hits, vec![13]);
}

#[test]
fn an_element_crossing_the_root_bounds_stays_findable_after_a_split() {
    let config = SpatialMapConfig3D {
        bounds: Aabb3D::from_min_max(Vector3::splat(-10.0), Vector3::splat(10.0)),
        max_leaf_elements: leaf_size(1),
        max_depth: 4,
    };
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(config);
    // In the +++ half on every axis, but past the root's +x face.
    let crossing = Aabb3D::from_min_max(Vector3::new(5.0, 1.0, 1.0), Vector3::new(15.0, 2.0, 2.0));
    let handle = map.insert(crossing, 1);
    map.insert(cube_at(Vector3::splat(-5.0), 1.0), 2);
    map.insert(cube_at(Vector3::splat(3.0), 1.0), 3);
    let beyond = Aabb3D::from_min_max(Vector3::new(12.0, 1.0, 1.0), Vector3::new(14.0, 2.0, 2.0));
    assert_eq!(map.query_aabb(beyond).copied().collect::<Vec<_>>(), vec![1]);
    assert_eq!(
        map.query_sphere(Vector3::new(14.0, 1.5, 1.5), 0.5)
            .copied()
            .collect::<Vec<_>>(),
        vec![1]
    );

    // Moving it inside and back out again keeps it findable.
    assert!(map.update(handle, cube_at(Vector3::splat(6.0), 1.0)));
    assert!(map.update(handle, crossing));
    assert_eq!(map.query_aabb(beyond).copied().collect::<Vec<_>>(), vec![1]);
}

#[test]
fn zero_volume_query_aabb_finds_containing_element() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let elem = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    let _h = map.insert(elem, 5);
    let point = Vector3::new(0.25, 0.0, -0.5);
    let degenerate = Aabb3D::from_min_max(point, point);
    let hits: Vec<u32> = map.query_aabb(degenerate).copied().collect();
    assert_eq!(hits, vec![5]);
}

#[test]
fn update_moves_element_to_new_location() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let old_aabb = cube_at(Vector3::new(-200.0, -200.0, -200.0), 1.0);
    let new_aabb = cube_at(Vector3::new(300.0, 300.0, 300.0), 1.0);
    let h = map.insert(old_aabb, 4);
    assert!(map.update(h, new_aabb));
    let old_hits: Vec<u32> = map.query_aabb(old_aabb).copied().collect();
    let new_hits: Vec<u32> = map.query_aabb(new_aabb).copied().collect();
    assert!(old_hits.is_empty());
    assert_eq!(new_hits, vec![4]);
}

#[test]
fn clear_drops_all_elements() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    for i in 0..50 {
        map.insert(cube_at(Vector3::splat(i as f32), 0.5), i);
    }
    assert_eq!(map.len(), 50);
    map.clear();
    assert_eq!(map.len(), 0);
    let big = Aabb3D::from_min_max(Vector3::splat(-1024.0), Vector3::splat(1024.0));
    assert_eq!(map.query_aabb(big).count(), 0);
}

#[test]
fn rebuild_preserves_live_elements() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let mut handles = Vec::new();
    for i in 0..100u32 {
        let aabb = cube_at(Vector3::new(i as f32, 0.0, 0.0), 0.5);
        handles.push((map.insert(aabb, i), aabb));
    }
    // Remove every second element.
    for (h, _) in handles.iter().step_by(2) {
        assert!(map.remove(*h).is_some());
    }
    assert_eq!(map.len(), 50);
    map.rebuild();
    assert_eq!(map.len(), 50);
    // Every still-live original value must show up in a query at its AABB.
    for (i, (_, aabb)) in handles.iter().enumerate() {
        if i % 2 == 0 {
            continue;
        }
        let hits: Vec<u32> = map.query_aabb(*aabb).copied().collect();
        assert!(
            hits.contains(&(i as u32)),
            "value {} missing from query at {:?}",
            i,
            aabb
        );
    }
}

#[test]
fn rebuild_keeps_every_handle() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let handles: Vec<_> = (0..40)
        .map(|i| map.insert(cube_at(Vector3::splat(i as f32 * 8.0), 0.5), i))
        .collect();
    assert_eq!(map.remove(handles[0]), Some(0));
    map.rebuild();
    assert_eq!(map.len(), 39);
    assert_eq!(map.remove(handles[0]), None);
    let moved = cube_at(Vector3::splat(-500.0), 0.5);
    assert!(map.update(handles[39], moved));
    assert_eq!(map.query_aabb(moved).copied().collect::<Vec<_>>(), vec![39]);
    for (value, handle) in handles.into_iter().enumerate().skip(1) {
        assert_eq!(map.remove(handle), Some(value as u32));
    }
    assert!(map.is_empty());
}

#[test]
fn clear_leaves_old_handles_stale_when_slots_are_used_again() {
    let mut map: SpatialMap2D<u32> = SpatialMap2D::new(SpatialMapConfig2D::default());
    let unset = SpatialHandle::from_raw_parts(0, 0);
    let old = map.insert(square_at(Vector2::ZERO, 1.0), 1);
    assert_ne!(old, unset);
    assert_eq!(map.remove(unset), None);
    map.clear();
    assert!(!map.update(old, square_at(Vector2::ZERO, 1.0)));
    let new = map.insert(square_at(Vector2::ZERO, 1.0), 2);
    assert_eq!(new.index(), old.index());
    assert_eq!(map.remove(old), None);
    assert_eq!(map.remove(new), Some(2));
}

#[test]
fn a_config_builds_from_its_defaults() {
    let bounds = Rect::from_min_max(Vector2::ZERO, Vector2::splat(4.0));
    let config = SpatialMapConfig2D::default()
        .with_bounds(bounds)
        .with_max_leaf_elements(leaf_size(3))
        .with_max_depth(0);
    assert_eq!(
        config,
        SpatialMapConfig2D {
            bounds,
            max_leaf_elements: leaf_size(3),
            max_depth: 0,
        }
    );
    let bounds = cube_at(Vector3::ZERO, 4.0);
    let config = SpatialMapConfig3D::default()
        .with_bounds(bounds)
        .with_max_leaf_elements(leaf_size(3))
        .with_max_depth(0);
    assert_eq!(
        config,
        SpatialMapConfig3D {
            bounds,
            max_leaf_elements: leaf_size(3),
            max_depth: 0,
        }
    );
}

#[test]
fn query_sphere_matches_containing_element() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::new(5.0, 0.0, 0.0), 1.0);
    let _h = map.insert(aabb, 11);
    let hits: Vec<u32> = map.query_sphere(Vector3::new(5.5, 0.5, 0.5), 0.1).copied().collect();
    assert_eq!(hits, vec![11]);
    assert_eq!(map.query_sphere(Vector3::splat(100.0), 0.1).count(), 0);
}

#[test]
fn query_aabb_into_clears_first() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::ZERO, 1.0);
    map.insert(aabb, 1);
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    let n = map.query_aabb_into(aabb, &mut out);
    assert_eq!(n, 1);
    assert_eq!(out, vec![&1]);
}

#[test]
fn query_sphere_into_clears_first() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let aabb = cube_at(Vector3::ZERO, 1.0);
    map.insert(aabb, 7);
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    let n = map.query_sphere_into(Vector3::new(0.5, 0.5, 0.5), 0.1, &mut out);
    assert_eq!(n, 1);
    assert_eq!(out, vec![&7]);
}

fn box_frustum_at(c: Vector3, r: f32) -> Frustum {
    use acacia_core::Plane;
    Frustum::new(
        Plane::from_normal_and_point(Vector3::UNIT_X, c - Vector3::UNIT_X * r),
        Plane::from_normal_and_point(-Vector3::UNIT_X, c + Vector3::UNIT_X * r),
        Plane::from_normal_and_point(Vector3::UNIT_Y, c - Vector3::UNIT_Y * r),
        Plane::from_normal_and_point(-Vector3::UNIT_Y, c + Vector3::UNIT_Y * r),
        Plane::from_normal_and_point(Vector3::UNIT_Z, c - Vector3::UNIT_Z * r),
        Plane::from_normal_and_point(-Vector3::UNIT_Z, c + Vector3::UNIT_Z * r),
    )
}

fn box_frustum(r: f32) -> Frustum {
    box_frustum_at(Vector3::ZERO, r)
}

#[test]
fn query_frustum_into_clears_first() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    map.insert(cube_at(Vector3::splat(-0.5), 1.0), 3);
    map.insert(cube_at(Vector3::splat(50.0), 1.0), 4);
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    let n = map.query_frustum_into(&box_frustum(2.0), &mut out);
    assert_eq!(n, 1);
    assert_eq!(out.iter().map(|v| **v).collect::<Vec<_>>(), vec![3]);
}

#[test]
fn insert_batch_inserts_all() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    map.insert_batch((0..5u32).map(|i| (cube_at(Vector3::splat(i as f32), 0.5), i)));
    assert_eq!(map.len(), 5);
}

#[test]
fn query_sphere_negative_radius_is_empty() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    map.insert(cube_at(Vector3::ZERO, 1.0), 1);
    assert_eq!(map.query_sphere(Vector3::ZERO, -1.0).count(), 0);
}

#[test]
fn queries_skip_dead_slots() {
    // Two elements share the root octant; removing one leaves a dead slot
    // that every query type must skip without yielding it.
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let h = map.insert(cube_at(Vector3::new(0.0, 0.0, 0.0), 0.5), 1);
    map.insert(cube_at(Vector3::new(0.2, 0.0, 0.0), 0.5), 2);
    assert!(map.remove(h).is_some());

    let region = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    let aabb_hits: Vec<u32> = map.query_aabb(region).copied().collect();
    assert_eq!(aabb_hits, vec![2]);
    let sphere_hits: Vec<u32> = map.query_sphere(Vector3::ZERO, 2.0).copied().collect();
    assert_eq!(sphere_hits, vec![2]);
    let frustum_hits: Vec<u32> = map.query_frustum(&box_frustum(2.0)).copied().collect();
    assert_eq!(frustum_hits, vec![2]);
}

#[test]
fn query_frustum_culls_and_recurses_on_subdivided_tree() {
    // Spread elements widely so the octree subdivides into children, then a
    // small box frustum near the origin must cull far children, recurse into
    // near ones, and return only elements inside the frustum.
    let mut map: SpatialMap3D<i32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    for x in -5..=5 {
        for y in -5..=5 {
            let id = x * 100 + y;
            let center = Vector3::new(x as f32 * 30.0, y as f32 * 30.0, 0.0);
            map.insert(Aabb3D::from_center_half_extents(center, Vector3::splat(0.5)), id);
        }
    }
    map.insert(
        Aabb3D::from_center_half_extents(Vector3::splat(500.0), Vector3::splat(1.0)),
        7777,
    );
    // A small frustum around the far +++ element: the seven first-level
    // children that span a negative range on some axis are culled; only the
    // +++ child is recursed into.
    let hits: Vec<i32> = map
        .query_frustum(&box_frustum_at(Vector3::splat(500.0), 40.0))
        .copied()
        .collect();
    assert_eq!(hits, vec![7777]);
}

#[test]
fn update_no_op_and_relocate_branches() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    // Out-of-range handle.
    assert!(!map.update(SpatialHandle::from_raw_parts(9999, 1), cube_at(Vector3::ZERO, 1.0)));
    // Removed handle.
    let h = map.insert(cube_at(Vector3::ZERO, 1.0), 1);
    assert!(map.remove(h).is_some());
    assert!(!map.update(h, cube_at(Vector3::splat(50.0), 1.0)));
    assert_eq!(map.len(), 0);

    // Live element relocated far enough to move to a different octant.
    let h2 = map.insert(cube_at(Vector3::ZERO, 0.5), 2);
    for i in 0..40 {
        map.insert(cube_at(Vector3::splat(i as f32 * 8.0), 0.5), 100 + i);
    }
    assert!(map.update(h2, cube_at(Vector3::splat(180.0), 0.5)));
    let hits: Vec<u32> = map.query_aabb(cube_at(Vector3::splat(180.0), 0.5)).copied().collect();
    assert!(hits.contains(&2));
}

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

fn random_aabbs(rng: &mut StdRng, n: usize, world_range: f32, max_size: f32) -> Vec<Aabb3D> {
    (0..n)
        .map(|_| {
            let center = Vector3::new(
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
            );
            let half = Vector3::new(
                rng.random_range(0.1..max_size),
                rng.random_range(0.1..max_size),
                rng.random_range(0.1..max_size),
            );
            Aabb3D::from_center_half_extents(center, half)
        })
        .collect()
}

#[test]
fn aabb_query_matches_brute_force_on_500_entities() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
    let entities = random_aabbs(&mut rng, 500, 500.0, 8.0);
    let map: SpatialMap3D<usize> =
        SpatialMap3D::build(SpatialMapConfig3D::default(), entities.iter().copied().zip(0..));

    let queries = random_aabbs(&mut rng, 100, 500.0, 50.0);
    for q in &queries {
        let mut tree_hits: Vec<usize> = map.query_aabb(*q).copied().collect();
        tree_hits.sort();
        let mut brute: Vec<usize> = entities
            .iter()
            .enumerate()
            .filter(|(_, a)| a.intersects(q))
            .map(|(i, _)| i)
            .collect();
        brute.sort();
        assert_eq!(tree_hits, brute, "mismatch on query {:?}", q);
    }
}

#[test]
fn sphere_query_matches_brute_force_on_2000_entities() {
    let mut rng = StdRng::seed_from_u64(0xBEEF_u64);
    let entities = random_aabbs(&mut rng, 2_000, 500.0, 4.0);
    let map: SpatialMap3D<usize> =
        SpatialMap3D::build(SpatialMapConfig3D::default(), entities.iter().copied().zip(0..));

    for _ in 0..50 {
        let center = Vector3::new(
            rng.random_range(-500.0..500.0),
            rng.random_range(-500.0..500.0),
            rng.random_range(-500.0..500.0),
        );
        let radius: f32 = rng.random_range(5.0..40.0);
        let mut tree_hits: Vec<usize> = map.query_sphere(center, radius).copied().collect();
        tree_hits.sort();
        let mut brute: Vec<usize> = entities
            .iter()
            .enumerate()
            .filter(|(_, a)| a.intersects_sphere(center, radius))
            .map(|(i, _)| i)
            .collect();
        brute.sort();
        assert_eq!(
            tree_hits, brute,
            "mismatch on sphere center {:?} radius {}",
            center, radius
        );
    }
}

use proptest::prelude::*;

fn arb_aabb() -> impl Strategy<Value = Aabb3D> {
    (
        -100f32..100f32,
        -100f32..100f32,
        -100f32..100f32,
        0.1f32..10f32,
        0.1f32..10f32,
        0.1f32..10f32,
    )
        .prop_map(|(cx, cy, cz, hx, hy, hz)| {
            Aabb3D::from_center_half_extents(Vector3::new(cx, cy, cz), Vector3::new(hx, hy, hz))
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]
    #[test]
    fn aabb_query_completeness(
        elements in prop::collection::vec(arb_aabb(), 0..50),
        query in arb_aabb(),
    ) {
        let config = SpatialMapConfig3D {
            bounds: Aabb3D::from_min_max(Vector3::splat(-128.0), Vector3::splat(128.0)),
            max_leaf_elements: leaf_size(4),
            max_depth: 5,
        };
        let map: SpatialMap3D<usize> =
            SpatialMap3D::build(config, elements.iter().copied().zip(0..));
        let mut tree_hits: Vec<usize> = map.query_aabb(query).copied().collect();
        tree_hits.sort();
        let mut brute: Vec<usize> = elements
            .iter()
            .enumerate()
            .filter(|(_, a)| a.intersects(&query))
            .map(|(i, _)| i)
            .collect();
        brute.sort();
        prop_assert_eq!(tree_hits, brute);
    }
}

fn unit_frustum() -> Frustum {
    use acacia_core::Plane;
    Frustum::new(
        Plane::from_normal_and_point(Vector3::UNIT_X, Vector3::new(-1.0, 0.0, 0.0)),
        Plane::from_normal_and_point(-Vector3::UNIT_X, Vector3::new(1.0, 0.0, 0.0)),
        Plane::from_normal_and_point(Vector3::UNIT_Y, Vector3::new(0.0, -1.0, 0.0)),
        Plane::from_normal_and_point(-Vector3::UNIT_Y, Vector3::new(0.0, 1.0, 0.0)),
        Plane::from_normal_and_point(Vector3::UNIT_Z, Vector3::new(0.0, 0.0, -1.0)),
        Plane::from_normal_and_point(-Vector3::UNIT_Z, Vector3::new(0.0, 0.0, 1.0)),
    )
}

#[test]
fn frustum_query_excludes_outside_elements() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let inside = cube_at(Vector3::new(-0.25, -0.25, -0.25), 0.1);
    let outside = cube_at(Vector3::new(50.0, 50.0, 50.0), 0.1);
    map.insert(inside, 1);
    map.insert(outside, 2);
    let f = unit_frustum();
    let mut hits: Vec<u32> = map.query_frustum(&f).copied().collect();
    hits.sort();
    assert_eq!(hits, vec![1]);
}

fn square_at(min: Vector2, size: f32) -> Rect {
    Rect::from_min_max(min, min + Vector2::splat(size))
}

#[test]
fn config_2d_defaults_match_the_3d_ones() {
    let config = SpatialMapConfig2D::default();
    assert_eq!(
        config.bounds,
        Rect::from_min_max(Vector2::splat(-1024.0), Vector2::splat(1024.0))
    );
    assert_eq!(config.max_leaf_elements.get(), 16);
    assert_eq!(config.max_depth, 8);
}

#[test]
fn map_2d_inserts_queries_moves_and_removes() {
    let config = SpatialMapConfig2D {
        bounds: Rect::from_min_max(Vector2::splat(-64.0), Vector2::splat(64.0)),
        max_leaf_elements: leaf_size(2),
        max_depth: 4,
    };
    let mut map: SpatialMap2D<u32> = SpatialMap2D::new(config);
    assert!(map.is_empty());
    let origin = map.insert(square_at(Vector2::ZERO, 1.0), 1);
    map.insert_batch([
        (square_at(Vector2::splat(10.0), 1.0), 2),
        (square_at(Vector2::splat(-30.0), 1.0), 3),
    ]);
    // Reaches past the root bounds, so it must stay findable at the root.
    map.insert(Rect::from_min_max(Vector2::new(60.0, 0.0), Vector2::new(70.0, 1.0)), 4);
    assert_eq!(map.len(), 4);
    assert!(!map.is_empty());

    let mut hits: Vec<u32> = map.query_rect(square_at(Vector2::splat(-0.5), 1.0)).copied().collect();
    assert_eq!(hits, vec![1]);
    hits = map.query_circle(Vector2::splat(10.5), 0.25).copied().collect();
    assert_eq!(hits, vec![2]);
    hits = map
        .query_rect(square_at(Vector2::new(65.0, 0.0), 0.5))
        .copied()
        .collect();
    assert_eq!(hits, vec![4]);
    assert_eq!(map.query_circle(Vector2::ZERO, -1.0).count(), 0);

    assert!(map.update(origin, square_at(Vector2::splat(-30.5), 1.0)));
    let mut out = vec![&99];
    assert_eq!(map.query_rect_into(square_at(Vector2::splat(-31.0), 2.0), &mut out), 2);
    out.sort();
    assert_eq!(out, vec![&1, &3]);
    let mut out = Vec::new();
    assert_eq!(map.query_circle_into(Vector2::ZERO, 1.0, &mut out), 0);
    assert_eq!(map.query_circle_into(Vector2::splat(10.5), 1.0, &mut out), 1);
    assert_eq!(out, vec![&2]);
    assert_eq!(map.query_circle_into(Vector2::ZERO, -1.0, &mut out), 0);
    assert!(out.is_empty());

    assert_eq!(map.remove(origin), Some(1));
    assert_eq!(map.remove(origin), None);
    assert!(!map.update(origin, square_at(Vector2::ZERO, 1.0)));
    assert_eq!(map.len(), 3);

    map.rebuild();
    let everything = Rect::from_min_max(Vector2::splat(-100.0), Vector2::splat(100.0));
    let mut all: Vec<u32> = map.query_rect(everything).copied().collect();
    all.sort();
    assert_eq!(all, vec![2, 3, 4]);

    map.clear();
    assert!(map.is_empty());
    assert_eq!(map.query_rect(everything).count(), 0);
}

fn random_rects(rng: &mut StdRng, n: usize, world_range: f32, max_size: f32) -> Vec<Rect> {
    (0..n)
        .map(|_| {
            let center = Vector2::new(
                rng.random_range(-world_range..world_range),
                rng.random_range(-world_range..world_range),
            );
            let half = Vector2::new(rng.random_range(0.1..max_size), rng.random_range(0.1..max_size));
            Rect::from_center_half_extents(center, half)
        })
        .collect()
}

#[test]
fn rect_and_circle_queries_match_brute_force_on_1000_entities() {
    let mut rng = StdRng::seed_from_u64(0x2D_u64);
    let entities = random_rects(&mut rng, 1_000, 500.0, 8.0);
    let map: SpatialMap2D<usize> =
        SpatialMap2D::build(SpatialMapConfig2D::default(), entities.iter().copied().zip(0..));

    for query in random_rects(&mut rng, 100, 500.0, 50.0) {
        let mut tree_hits: Vec<usize> = map.query_rect(query).copied().collect();
        tree_hits.sort();
        let brute: Vec<usize> = (0..entities.len()).filter(|&i| entities[i].intersects(query)).collect();
        assert_eq!(tree_hits, brute, "mismatch on rect {query:?}");
    }
    for _ in 0..50 {
        let center = Vector2::new(rng.random_range(-500.0..500.0), rng.random_range(-500.0..500.0));
        let radius: f32 = rng.random_range(5.0..40.0);
        let mut tree_hits: Vec<usize> = map.query_circle(center, radius).copied().collect();
        tree_hits.sort();
        let brute: Vec<usize> = (0..entities.len())
            .filter(|&i| entities[i].intersects_circle(center, radius))
            .collect();
        assert_eq!(tree_hits, brute, "mismatch on circle {center:?} radius {radius}");
    }
}

fn first_entry<B>(entities: &[B], max: f32, entry: impl Fn(&B) -> Option<f32>) -> Option<f32> {
    entities
        .iter()
        .filter_map(entry)
        .filter(|d| *d <= max)
        .min_by(f32::total_cmp)
}

#[test]
fn point_ray_and_nearest_queries_match_brute_force_in_3d() {
    let mut rng = StdRng::seed_from_u64(0x3D_u64);
    let mut entities = random_aabbs(&mut rng, 400, 200.0, 6.0);
    // Wholly outside the root bounds, so it lives at the root.
    entities.push(Aabb3D::from_min_max(
        Vector3::new(1000.0, -1.0, -1.0),
        Vector3::new(1100.0, 1.0, 1.0),
    ));
    let config = SpatialMapConfig3D {
        bounds: Aabb3D::from_min_max(Vector3::splat(-256.0), Vector3::splat(256.0)),
        max_leaf_elements: leaf_size(4),
        max_depth: 6,
    };
    let map = SpatialMap3D::build(config, entities.iter().copied().zip(0usize..));
    let random_point = |rng: &mut StdRng| {
        Vector3::new(
            rng.random_range(-220.0..220.0),
            rng.random_range(-220.0..220.0),
            rng.random_range(-220.0..220.0),
        )
    };

    for _ in 0..60 {
        let point = random_point(&mut rng);
        let mut hits: Vec<usize> = map.query_point(point).copied().collect();
        hits.sort();
        let brute: Vec<usize> = (0..entities.len())
            .filter(|&i| entities[i].contains_point(point))
            .collect();
        assert_eq!(hits, brute, "point {point:?}");
        let mut out = vec![&usize::MAX];
        assert_eq!(map.query_point_into(point, &mut out), brute.len());
        assert_eq!(out.len(), brute.len());

        let nearest = map.nearest(point).expect("the map is not empty");
        let lowest = entities
            .iter()
            .map(|a| a.closest_point(point).distance_squared(point))
            .min_by(f32::total_cmp);
        assert_eq!(Some(nearest.distance_sq), lowest);
        assert_eq!(nearest.position, entities[*nearest.value].closest_point(point));

        let direction = random_point(&mut rng);
        let max = rng.random_range(50.0..400.0);
        let ray = Ray::new(point, direction);
        let hit = map.raycast(point, direction, max);
        assert_eq!(
            hit.as_ref().map(|h| h.distance),
            first_entry(&entities, max, |a| ray.intersect_aabb(a))
        );
        if let Some(hit) = hit {
            assert_eq!(ray.intersect_aabb(&entities[*hit.value]), Some(hit.distance));
        }
    }

    let toward_outside = map
        .raycast(Vector3::new(900.0, 0.0, 0.0), Vector3::UNIT_X, 200.0)
        .expect("the ray reaches the element outside the root");
    assert_eq!((*toward_outside.value, toward_outside.distance), (400, 100.0));
    for length in [0.5, 4.0] {
        let hit = map.raycast(Vector3::new(900.0, 0.0, 0.0), Vector3::UNIT_X * length, 200.0);
        assert_eq!(hit.map(|h| h.distance), Some(100.0));
        assert!(
            map.raycast(Vector3::new(900.0, 0.0, 0.0), Vector3::UNIT_X * length, 99.0)
                .is_none()
        );
    }
    assert_eq!(
        map.query_point(Vector3::new(1050.0, 0.0, 0.0))
            .copied()
            .collect::<Vec<_>>(),
        vec![400]
    );
    assert!(map.raycast(Vector3::ZERO, Vector3::ZERO, 10.0).is_none());
    assert!(map.raycast(Vector3::ZERO, Vector3::UNIT_X, 0.0).is_none());
    let empty: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    assert!(empty.nearest(Vector3::ZERO).is_none());
    assert!(empty.raycast(Vector3::ZERO, Vector3::UNIT_X, 10.0).is_none());
}

#[test]
fn point_ray_and_nearest_queries_match_brute_force_in_2d() {
    let mut rng = StdRng::seed_from_u64(0x2D2D_u64);
    let mut entities = random_rects(&mut rng, 400, 200.0, 6.0);
    entities.push(Rect::from_min_max(
        Vector2::new(1000.0, -1.0),
        Vector2::new(1100.0, 1.0),
    ));
    let config = SpatialMapConfig2D {
        bounds: Rect::from_min_max(Vector2::splat(-256.0), Vector2::splat(256.0)),
        max_leaf_elements: leaf_size(4),
        max_depth: 6,
    };
    let map = SpatialMap2D::build(config, entities.iter().copied().zip(0usize..));
    let random_point =
        |rng: &mut StdRng| Vector2::new(rng.random_range(-220.0..220.0), rng.random_range(-220.0..220.0));

    for _ in 0..60 {
        let point = random_point(&mut rng);
        let mut hits: Vec<usize> = map.query_point(point).copied().collect();
        hits.sort();
        let brute: Vec<usize> = (0..entities.len()).filter(|&i| entities[i].contains(point)).collect();
        assert_eq!(hits, brute, "point {point:?}");
        let mut out = vec![&usize::MAX];
        assert_eq!(map.query_point_into(point, &mut out), brute.len());
        assert_eq!(out.len(), brute.len());

        let nearest = map.nearest(point).expect("the map is not empty");
        let lowest = entities
            .iter()
            .map(|r| r.closest_point(point).distance_squared(point))
            .min_by(f32::total_cmp);
        assert_eq!(Some(nearest.distance_sq), lowest);
        assert_eq!(nearest.position, entities[*nearest.value].closest_point(point));

        let direction = random_point(&mut rng);
        let max = rng.random_range(50.0..400.0);
        let ray = Ray2D::new(point, direction);
        let hit = map.raycast(point, direction, max);
        assert_eq!(
            hit.as_ref().map(|h| h.distance),
            first_entry(&entities, max, |r| ray.intersect_rect(r))
        );
        if let Some(hit) = hit {
            assert_eq!(ray.intersect_rect(&entities[*hit.value]), Some(hit.distance));
        }
    }

    let toward_outside = map
        .raycast(Vector2::new(900.0, 0.0), Vector2::UNIT_X, 200.0)
        .expect("the ray reaches the element outside the root");
    assert_eq!((*toward_outside.value, toward_outside.distance), (400, 100.0));
    assert!(map.raycast(Vector2::ZERO, Vector2::ZERO, 10.0).is_none());
    assert!(map.raycast(Vector2::ZERO, Vector2::UNIT_X, -1.0).is_none());
    let empty: SpatialMap2D<u32> = SpatialMap2D::new(SpatialMapConfig2D::default());
    assert!(empty.nearest(Vector2::ZERO).is_none());
    assert!(empty.raycast(Vector2::ZERO, Vector2::UNIT_X, 10.0).is_none());
}

#[test]
fn coincident_points_without_a_depth_limit_stop_splitting_at_f32_precision() {
    let config = SpatialMapConfig3D {
        bounds: Aabb3D::from_min_max(Vector3::splat(-1024.0), Vector3::splat(1024.0)),
        max_leaf_elements: leaf_size(1),
        max_depth: u32::MAX,
    };
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(config);
    let point = Aabb3D::from_min_max(Vector3::splat(3.0), Vector3::splat(3.0));
    let handles: Vec<_> = (0..64).map(|value| map.insert(point, value)).collect();
    assert_eq!(map.len(), 64);

    let mut hits: Vec<u32> = map.query_aabb(point).copied().collect();
    hits.sort();
    assert_eq!(hits, (0..64).collect::<Vec<_>>());
    assert_eq!(map.query_sphere(Vector3::splat(3.0), 0.5).count(), 64);
    let elsewhere = Aabb3D::from_min_max(Vector3::splat(-2.0), Vector3::splat(-1.0));
    assert_eq!(map.query_aabb(elsewhere).count(), 0);

    for (value, handle) in handles.into_iter().enumerate() {
        assert_eq!(map.remove(handle), Some(value as u32));
    }
    assert!(map.is_empty());
    assert_eq!(map.query_aabb(point).count(), 0);
}

#[test]
fn coincident_points_stop_splitting_where_the_center_overflows() {
    let config = SpatialMapConfig2D {
        bounds: rect_between(
            Vector2::new(-3.0e38, 1.0e38).to_glam(),
            Vector2::new(3.0e38, 3.0e38).to_glam(),
        ),
        max_leaf_elements: leaf_size(1),
        max_depth: u32::MAX,
    };
    let mut map: SpatialMap2D<u32> = SpatialMap2D::new(config);
    let point = Rect::from_min_max(Vector2::new(5.0, 2.0e38), Vector2::new(5.0, 2.0e38));
    let handles: Vec<_> = (0..16).map(|value| map.insert(point, value)).collect();

    let mut hits: Vec<u32> = map.query_rect(point).copied().collect();
    hits.sort();
    assert_eq!(hits, (0..16).collect::<Vec<_>>());
    for (value, handle) in handles.into_iter().enumerate() {
        assert_eq!(map.remove(handle), Some(value as u32));
    }
    assert!(map.is_empty());
}
