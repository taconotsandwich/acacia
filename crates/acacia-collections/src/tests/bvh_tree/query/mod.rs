use super::*;
use crate::bvh_tree::BvhTree3D;
use crate::handle::BvhHandle;
use acacia_core::Aabb3D;
use glam::Vec3;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

fn cube_at(min: Vec3, size: f32) -> Aabb3D {
    Aabb3D::from_min_max(min, min + Vec3::splat(size))
}

#[test]
fn raycast_axis_aligned_hits_single_box() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = Aabb3D::from_min_max(Vec3::new(5.0, -0.5, -0.5), Vec3::new(6.0, 0.5, 0.5));
    tree.insert(aabb, 7);
    let hits: Vec<_> = tree.raycast_all(Vec3::ZERO, Vec3::X, 100.0).collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(*hits[0].value, 7);
    assert!((hits[0].distance - 5.0).abs() < 1e-4);
}

#[test]
fn raycast_zero_direction_is_empty() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(cube_at(Vec3::ZERO, 1.0), 1);
    assert_eq!(tree.raycast_all(Vec3::ZERO, Vec3::ZERO, 10.0).count(), 0);
}

#[test]
fn raycast_respects_max_distance() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let near = Aabb3D::from_min_max(Vec3::new(1.0, -0.5, -0.5), Vec3::new(2.0, 0.5, 0.5));
    let far = Aabb3D::from_min_max(Vec3::new(50.0, -0.5, -0.5), Vec3::new(51.0, 0.5, 0.5));
    tree.insert(near, 1);
    tree.insert(far, 2);
    let hits: Vec<u32> = tree.raycast_all(Vec3::ZERO, Vec3::X, 10.0).map(|h| *h.value).collect();
    assert_eq!(hits, vec![1]);
}

#[test]
fn raycast_into_appends_hits_by_distance() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(cube_at(Vec3::new(8.0, -0.5, -0.5), 1.0), 2);
    tree.insert(cube_at(Vec3::new(3.0, -0.5, -0.5), 1.0), 1);
    tree.insert(cube_at(Vec3::new(3.0, 10.0, -0.5), 1.0), 3);
    let first = tree.raycast_all(Vec3::ZERO, Vec3::X, 100.0).next().expect("a hit");
    let mut out = vec![first];
    let n = tree.raycast_all_into(Vec3::ZERO, Vec3::X, 100.0, &mut out);
    assert_eq!(n, 2);
    assert_eq!(out.iter().map(|h| *h.value).collect::<Vec<_>>(), vec![1, 1, 2]);
    assert_eq!(out.iter().map(|h| h.distance).collect::<Vec<_>>(), vec![3.0, 3.0, 8.0]);
    assert_eq!(tree.raycast_all_into(Vec3::ZERO, Vec3::ZERO, 100.0, &mut out), 0);
    assert_eq!(out.len(), 3);
}

#[test]
fn query_sphere_into_appends_and_refuses_a_negative_radius() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(cube_at(Vec3::ZERO, 1.0), 5);
    tree.insert(cube_at(Vec3::splat(20.0), 1.0), 6);
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    assert_eq!(tree.query_sphere_into(Vec3::splat(0.5), 0.25, &mut out), 1);
    assert_eq!(out.iter().map(|v| **v).collect::<Vec<_>>(), vec![999, 5]);
    assert_eq!(tree.query_sphere_into(Vec3::splat(0.5), -1.0, &mut out), 0);
    assert_eq!(out.len(), 2);
}

#[test]
fn query_aabb_into_appends() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = cube_at(Vec3::ZERO, 1.0);
    tree.insert(aabb, 1);
    let sentinel = 999u32;
    let mut out: Vec<&u32> = vec![&sentinel];
    let n = tree.query_aabb_into(aabb, &mut out);
    assert_eq!(n, 1);
    assert_eq!(out.len(), 2);
    assert_eq!(*out[0], 999);
    assert_eq!(*out[1], 1);
}

#[test]
fn query_sphere_finds_containing_aabb() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = cube_at(Vec3::new(5.0, 0.0, 0.0), 1.0);
    tree.insert(aabb, 11);
    let hits: Vec<u32> = tree.query_sphere(Vec3::new(5.5, 0.5, 0.5), 0.1).copied().collect();
    assert_eq!(hits, vec![11]);
    assert_eq!(tree.query_sphere(Vec3::splat(100.0), 0.5).count(), 0);
}

/// Overlap parity vs brute force.
#[test]
fn aabb_query_matches_brute_force_on_1000_entities() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
    let entities: Vec<Aabb3D> = (0..1000)
        .map(|_| {
            let center = Vec3::new(
                rng.random_range(-200.0..200.0),
                rng.random_range(-200.0..200.0),
                rng.random_range(-200.0..200.0),
            );
            let half = Vec3::new(
                rng.random_range(0.1..5.0),
                rng.random_range(0.1..5.0),
                rng.random_range(0.1..5.0),
            );
            Aabb3D::from_center_half_extents(center, half)
        })
        .collect();
    // Use indices as values so we can compare brute-force vs tree-walk by
    // the same key.
    let tree: BvhTree3D<usize> = BvhTree3D::build(entities.iter().copied().zip(0..));

    for _ in 0..200 {
        let center = Vec3::new(
            rng.random_range(-200.0..200.0),
            rng.random_range(-200.0..200.0),
            rng.random_range(-200.0..200.0),
        );
        let half = Vec3::new(
            rng.random_range(0.5..30.0),
            rng.random_range(0.5..30.0),
            rng.random_range(0.5..30.0),
        );
        let q = Aabb3D::from_center_half_extents(center, half);
        let mut tree_hits: Vec<usize> = tree.query_aabb(q).copied().collect();
        tree_hits.sort();
        let mut brute: Vec<usize> = entities
            .iter()
            .enumerate()
            .filter(|(_, a)| a.intersects(&q))
            .map(|(i, _)| i)
            .collect();
        brute.sort();
        assert_eq!(tree_hits, brute, "mismatch on query {:?}", q);
    }
}

/// Raycast results are non-decreasing in
/// distance and contain every brute-force hit.
#[test]
fn raycast_results_ordered_and_complete() {
    // 50 boxes along +X, every 2 units, centered on the X axis.
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let entities: Vec<Aabb3D> = (0..50u32)
        .map(|i| {
            let x = i as f32 * 2.0;
            Aabb3D::from_min_max(Vec3::new(x, -0.1, -0.1), Vec3::new(x + 1.0, 0.1, 0.1))
        })
        .collect();
    let mut handles: Vec<BvhHandle> = Vec::new();
    for (i, aabb) in entities.iter().enumerate() {
        handles.push(tree.insert(*aabb, i as u32));
    }

    let mut rng = StdRng::seed_from_u64(0xBEEF);
    for _ in 0..100 {
        let oy = rng.random_range(-0.05..0.05);
        let oz = rng.random_range(-0.05..0.05);
        let ox = rng.random_range(-10.0..30.0);
        let max = rng.random_range(5.0..120.0);
        let origin = Vec3::new(ox, oy, oz);
        let hits: Vec<RayHit<u32>> = tree.raycast_all(origin, Vec3::X, max).collect();

        // Non-decreasing distance ordering.
        for w in hits.windows(2) {
            assert!(
                w[0].distance <= w[1].distance + 1e-5,
                "raycast hits not ordered: {} > {}",
                w[0].distance,
                w[1].distance
            );
        }

        // Brute force: same predicate plus same max bound.
        let mut brute: Vec<u32> = entities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                acacia_core::Ray::new(origin, Vec3::X)
                    .intersect_aabb(a)
                    .filter(|d| *d <= max)
                    .map(|_| i as u32)
            })
            .collect();
        brute.sort();
        let mut tree_set: Vec<u32> = hits.iter().map(|h| *h.value).collect();
        tree_set.sort();
        assert_eq!(tree_set, brute);
    }
}

#[test]
fn point_first_hit_and_nearest_queries_match_brute_force() {
    let mut rng = StdRng::seed_from_u64(0xB1B1);
    let random_point = |rng: &mut StdRng, range: f32| {
        Vec3::new(
            rng.random_range(-range..range),
            rng.random_range(-range..range),
            rng.random_range(-range..range),
        )
    };
    let entities: Vec<Aabb3D> = (0..300)
        .map(|_| {
            Aabb3D::from_center_half_extents(random_point(&mut rng, 100.0), Vec3::splat(rng.random_range(0.5..5.0)))
        })
        .collect();
    let tree = BvhTree3D::build(entities.iter().copied().zip(0usize..));

    for _ in 0..60 {
        let point = random_point(&mut rng, 110.0);
        let mut hits: Vec<usize> = tree.query_point(point).copied().collect();
        hits.sort();
        let brute: Vec<usize> = (0..entities.len())
            .filter(|&i| entities[i].contains_point(point))
            .collect();
        assert_eq!(hits, brute);
        let mut out = vec![&usize::MAX];
        assert_eq!(tree.query_point_into(point, &mut out), brute.len());
        assert_eq!(out.len(), brute.len() + 1);

        let nearest = tree.nearest(point).expect("the tree is not empty");
        let lowest = entities
            .iter()
            .map(|a| a.closest_point(point).distance_squared(point))
            .min_by(f32::total_cmp);
        assert_eq!(Some(nearest.distance_sq), lowest);
        assert_eq!(nearest.position, entities[*nearest.value].closest_point(point));

        let direction = random_point(&mut rng, 1.0);
        let max = rng.random_range(20.0..250.0);
        let first = tree.raycast(point, direction, max);
        let all_first = tree.raycast_all(point, direction, max).next();
        assert_eq!(first.as_ref().map(|h| h.distance), all_first.map(|h| h.distance));
        if let Some(hit) = first {
            let ray = acacia_core::Ray::new(point, direction);
            assert_eq!(ray.intersect_aabb(&entities[*hit.value]), Some(hit.distance));
        }
    }

    assert!(tree.raycast(Vec3::ZERO, Vec3::ZERO, 10.0).is_none());
    assert!(tree.raycast(Vec3::ZERO, Vec3::X, 0.0).is_none());
    let empty: BvhTree3D<u32> = BvhTree3D::empty();
    assert!(empty.nearest(Vec3::ZERO).is_none());
    assert!(empty.raycast(Vec3::ZERO, Vec3::X, 10.0).is_none());
    assert_eq!(empty.query_point(Vec3::ZERO).count(), 0);
}
