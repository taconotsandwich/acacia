//! Canonical integration suite for `acacia-collections`.
//!
//! The canonical regression snapshots live in the
//! sibling test files and are intentionally not duplicated here:
//!   - `kd_tree_snapshot.rs`     — 1000 points x 50 queries
//!   - `spatial_map_snapshot.rs` — 200 elements x 20 queries
//!   - `bvh_tree_snapshot.rs`    — 100 AABBs x 10 rays

use acacia_collections::{BvhTree3D, KdTree3D, SpatialMap3D, SpatialMapConfig3D};
use acacia_core::{Aabb3D, Vector3};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// Deterministic seed used by every test that needs an RNG. Re-using
/// a single constant keeps reruns bit-for-bit identical across machines.
const SEED: u64 = 0xACAC1A;

fn random_points(rng: &mut StdRng, n: usize, range: f32) -> Vec<Vector3> {
    (0..n)
        .map(|_| {
            Vector3::new(
                rng.random_range(-range..range),
                rng.random_range(-range..range),
                rng.random_range(-range..range),
            )
        })
        .collect()
}

fn random_aabbs(rng: &mut StdRng, n: usize, world: f32, min_half: f32, max_half: f32) -> Vec<Aabb3D> {
    (0..n)
        .map(|_| {
            let center = Vector3::new(
                rng.random_range(-world..world),
                rng.random_range(-world..world),
                rng.random_range(-world..world),
            );
            let half = Vector3::new(
                rng.random_range(min_half..max_half),
                rng.random_range(min_half..max_half),
                rng.random_range(min_half..max_half),
            );
            Aabb3D::from_center_half_extents(center, half)
        })
        .collect()
}

fn brute_force_nearest(points: &[Vector3], query: Vector3) -> (usize, f32) {
    let mut best = (0usize, f32::INFINITY);
    for (i, p) in points.iter().enumerate() {
        let d = (*p - query).length_squared();
        if d < best.1 {
            best = (i, d);
        }
    }
    best
}

fn brute_force_aabb_overlap(elements: &[Aabb3D], query: Aabb3D) -> Vec<usize> {
    let mut hits: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, a)| a.intersects(&query))
        .map(|(i, _)| i)
        .collect();
    hits.sort();
    hits
}

fn brute_force_sphere_overlap(elements: &[Aabb3D], center: Vector3, radius: f32) -> Vec<usize> {
    let mut hits: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, a)| a.intersects_sphere(center, radius))
        .map(|(i, _)| i)
        .collect();
    hits.sort();
    hits
}

/// Slab-method ray/AABB entry distance. Mirrors the helper used by the BVH
/// raycast itself so the brute-force scan and the tree agree on which boxes
/// the ray crosses within `max_distance`.
fn ray_aabb_entry(aabb: &Aabb3D, origin: Vector3, direction: Vector3, max_distance: f32) -> Option<f32> {
    let mut t_min: f32 = 0.0;
    let mut t_max: f32 = max_distance;
    for axis in 0..3 {
        let (o, d, mn, mx) = match axis {
            0 => (origin.x, direction.x, aabb.min().x, aabb.max().x),
            1 => (origin.y, direction.y, aabb.min().y, aabb.max().y),
            _ => (origin.z, direction.z, aabb.min().z, aabb.max().z),
        };
        if d.abs() < f32::EPSILON {
            if o < mn || o > mx {
                return None;
            }
        } else {
            let inv = 1.0 / d;
            let mut t1 = (mn - o) * inv;
            let mut t2 = (mx - o) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            if t1 > t_min {
                t_min = t1;
            }
            if t2 < t_max {
                t_max = t2;
            }
            if t_min > t_max {
                return None;
            }
        }
    }
    Some(t_min)
}

// =============================================================================
// Section 13 — Integration Tests
// =============================================================================

/// KdTree3D nearest against brute-force on
/// 10,000 points and 1,000 queries.
#[test]
fn integration_kd_tree_nearest_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let points = random_points(&mut rng, 10_000, 100.0);
    let tree = KdTree3D::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

    let queries = random_points(&mut rng, 1_000, 120.0);
    for q in &queries {
        let bf = brute_force_nearest(&points, *q);
        let got = tree.nearest(*q).expect("non-empty tree must return a hit");
        assert_eq!(
            *got.value, bf.0,
            "kd-tree nearest disagrees with brute force at query {:?}",
            q
        );
        let tol = 1e-4_f32.max(bf.1 * 1e-6);
        assert!(
            (got.distance_sq - bf.1).abs() <= tol,
            "kd-tree distance mismatch at {:?}: tree={} brute={}",
            q,
            got.distance_sq,
            bf.1
        );
    }
}

/// SpatialMap3D AABB-range parity against
/// brute force on 500 entities with 100 query AABBs.
#[test]
fn integration_spatial_map_aabb_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    // World range smaller than the default bounds (1024) so every element
    // stays inside the configured root.
    let entities = random_aabbs(&mut rng, 500, 50.0, 0.5, 2.5);
    let map: SpatialMap3D<usize> =
        SpatialMap3D::build(SpatialMapConfig3D::default(), entities.iter().copied().zip(0..));

    let queries = random_aabbs(&mut rng, 100, 50.0, 2.5, 7.5);
    for q in &queries {
        let mut got: Vec<usize> = map.query_aabb(*q).copied().collect();
        got.sort();
        let brute = brute_force_aabb_overlap(&entities, *q);
        assert_eq!(got, brute, "spatial_map AABB query mismatch on {:?}", q);
    }
}

/// BvhTree3D AABB overlap parity against
/// brute force on 1,000 entities with 200 queries.
#[test]
fn integration_bvh_tree_aabb_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let entities = random_aabbs(&mut rng, 1_000, 200.0, 0.5, 5.0);
    let tree: BvhTree3D<usize> = BvhTree3D::build(entities.iter().copied().zip(0..));

    let queries = random_aabbs(&mut rng, 200, 200.0, 2.5, 30.0);
    for q in &queries {
        let mut got: Vec<usize> = tree.query_aabb(*q).copied().collect();
        got.sort();
        let brute = brute_force_aabb_overlap(&entities, *q);
        assert_eq!(got, brute, "bvh_tree AABB query mismatch on {:?}", q);
    }
}

/// KdTree3D k-nearest (k=10) parity against
/// a brute-force sort on 5,000 points with 500 queries.
#[test]
fn integration_kd_tree_k_nearest_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let points = random_points(&mut rng, 5_000, 100.0);
    let tree = KdTree3D::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

    let queries = random_points(&mut rng, 500, 120.0);
    let k = 10;
    for q in &queries {
        let mut bf: Vec<(usize, f32)> = points
            .iter()
            .enumerate()
            .map(|(i, p)| (i, (*p - *q).length_squared()))
            .collect();
        bf.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
        let bf_top: Vec<(usize, f32)> = bf.into_iter().take(k).collect();

        let got: Vec<_> = tree.k_nearest(*q, k).collect();
        assert_eq!(got.len(), k, "k_nearest returned wrong length");

        // Compare by distance. Ties on equal distance are allowed to differ in
        // index, so we only assert distances pointwise.
        for (i, (gr, (_, bf_d))) in got.iter().zip(bf_top.iter()).enumerate() {
            let tol = 1e-4_f32.max(bf_d * 1e-6);
            assert!(
                (gr.distance_sq - bf_d).abs() <= tol,
                "k_nearest distance mismatch at rank {} for query {:?}: tree={} brute={}",
                i,
                q,
                gr.distance_sq,
                bf_d
            );
        }

        // And as a stronger check that the *set* of returned indices matches the
        // brute-force top-k set (modulo ties at the k-th boundary).
        let got_idx: std::collections::HashSet<usize> = got.iter().map(|r| *r.value).collect();
        let bf_idx: std::collections::HashSet<usize> = bf_top.iter().map(|(i, _)| *i).collect();
        let symmetric_diff: Vec<&usize> = got_idx.symmetric_difference(&bf_idx).collect();
        if !symmetric_diff.is_empty() {
            // Tolerate disagreement only when both differing elements share the
            // k-th distance (a boundary tie). Otherwise it is a real bug.
            let kth_distance = bf_top.last().unwrap().1;
            for idx in symmetric_diff {
                let d = (points[*idx] - *q).length_squared();
                let tol = 1e-4_f32.max(kth_distance * 1e-6);
                assert!(
                    (d - kth_distance).abs() <= tol,
                    "k_nearest index mismatch at query {:?}: differing index {} has distance {} which is not on the k-th boundary {}",
                    q,
                    idx,
                    d,
                    kth_distance
                );
            }
        }
    }
}

/// SpatialMap3D sphere-query parity against
/// brute force on 2,000 entities and 50 random spheres.
#[test]
fn integration_spatial_map_sphere_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let entities = random_aabbs(&mut rng, 2_000, 500.0, 0.5, 4.0);
    let map: SpatialMap3D<usize> =
        SpatialMap3D::build(SpatialMapConfig3D::default(), entities.iter().copied().zip(0..));

    for _ in 0..50 {
        let center = Vector3::new(
            rng.random_range(-500.0..500.0),
            rng.random_range(-500.0..500.0),
            rng.random_range(-500.0..500.0),
        );
        let radius: f32 = rng.random_range(5.0..40.0);
        let mut got: Vec<usize> = map.query_sphere(center, radius).copied().collect();
        got.sort();
        let brute = brute_force_sphere_overlap(&entities, center, radius);
        assert_eq!(
            got, brute,
            "spatial_map sphere query mismatch at center={:?} radius={}",
            center, radius
        );
    }
}

/// BvhTree3D raycast ordering and
/// completeness on 500 boxes along +X, with 100 axis-aligned rays.
#[test]
fn integration_bvh_tree_raycast_ordering() {
    let entities: Vec<Aabb3D> = (0..500u32)
        .map(|i| {
            let x = i as f32 * 2.0;
            Aabb3D::from_min_max(Vector3::new(x, -0.5, -0.5), Vector3::new(x + 1.0, 0.5, 0.5))
        })
        .collect();
    let tree: BvhTree3D<u32> = BvhTree3D::build(entities.iter().copied().enumerate().map(|(i, a)| (a, i as u32)));

    let mut rng = StdRng::seed_from_u64(SEED);
    for _ in 0..100 {
        let oy = rng.random_range(-0.25..0.25);
        let oz = rng.random_range(-0.25..0.25);
        let ox = rng.random_range(-20.0..50.0);
        let max = rng.random_range(5.0..1100.0);
        let origin = Vector3::new(ox, oy, oz);

        let hits: Vec<_> = tree.raycast_all(origin, Vector3::UNIT_X, max).collect();

        // Non-decreasing distance ordering.
        for w in hits.windows(2) {
            assert!(
                w[0].distance <= w[1].distance + 1e-5,
                "raycast hits not ordered: {} > {}",
                w[0].distance,
                w[1].distance
            );
        }

        // Brute-force set: every AABB the ray crosses within `max`.
        let mut brute: Vec<u32> = entities
            .iter()
            .enumerate()
            .filter_map(|(i, a)| ray_aabb_entry(a, origin, Vector3::UNIT_X, max).map(|_| i as u32))
            .collect();
        brute.sort();
        let mut got_set: Vec<u32> = hits.iter().map(|h| *h.value).collect();
        got_set.sort();
        assert_eq!(
            got_set, brute,
            "raycast hit set disagrees with brute force at origin={:?} max={}",
            origin, max
        );
    }
}

// =============================================================================
// Section 13 — Failure Mode Tests
// =============================================================================

/// Failure mode: KdTree3D::nearest on an empty tree returns
/// `None` without panicking.
#[test]
fn failure_kd_tree_nearest_on_empty_returns_none() {
    let tree: KdTree3D<u32> = KdTree3D::empty();
    assert!(tree.nearest(Vector3::new(1.0, 2.0, 3.0)).is_none());
}

/// Failure mode: KdTree3D::k_nearest with k = 0 returns an empty
/// result.
#[test]
fn failure_kd_tree_k_nearest_with_zero_returns_empty() {
    let tree = KdTree3D::build([
        (Vector3::ZERO, 0u32),
        (Vector3::UNIT_X, 1),
        (Vector3::UNIT_Y, 2),
        (Vector3::UNIT_Z, 3),
    ]);
    assert!(tree.k_nearest(Vector3::ZERO, 0).next().is_none());
}

/// Failure mode: SpatialMap3D query with a zero-volume AABB
/// returns the element whose AABB contains the query point.
#[test]
fn failure_spatial_map_zero_volume_query_returns_contained() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let element = Aabb3D::from_min_max(Vector3::splat(-1.0), Vector3::splat(1.0));
    let _h = map.insert(element, 5);
    let point = Vector3::new(0.25, 0.0, -0.5);
    let degenerate = Aabb3D::from_min_max(point, point);
    let hits: Vec<u32> = map.query_aabb(degenerate).copied().collect();
    assert_eq!(hits, vec![5]);
}

/// Failure mode: SpatialMap3D insert with an AABB outside the
/// configured world bounds still succeeds; a query at that location finds it.
#[test]
fn failure_spatial_map_out_of_bounds_insert_succeeds() {
    let mut map: SpatialMap3D<u32> = SpatialMap3D::new(SpatialMapConfig3D::default());
    let center = Vector3::splat(10_000.0);
    let aabb = Aabb3D::from_center_half_extents(center, Vector3::splat(0.5));
    let _h = map.insert(aabb, 13);
    assert_eq!(map.len(), 1);
    let hits: Vec<u32> = map.query_aabb(aabb).copied().collect();
    assert_eq!(hits, vec![13]);
}

/// Failure mode: BvhTree3D::remove called twice on the same
/// handle returns `None` on the second call without panicking.
#[test]
fn failure_bvh_tree_remove_stale_handle_returns_none() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    let aabb = Aabb3D::from_min_max(Vector3::ZERO, Vector3::ONE);
    let h = tree.insert(aabb, 9);
    assert_eq!(tree.remove(h), Some(9));
    assert_eq!(tree.remove(h), None);
}

/// Failure mode: BvhTree3D::raycast with a zero-length direction
/// vector returns no hits without panicking.
#[test]
fn failure_bvh_tree_raycast_zero_length_direction_returns_empty() {
    let mut tree: BvhTree3D<u32> = BvhTree3D::empty();
    tree.insert(Aabb3D::from_min_max(Vector3::ZERO, Vector3::ONE), 1);
    let hits: Vec<_> = tree.raycast_all(Vector3::ZERO, Vector3::ZERO, 10.0).collect();
    assert!(hits.is_empty());
}
