//! Canonical phase-gate integration suite for `acacia-collections`.
//!
//! This file is the formal acceptance gate for the crate, per the design notes
//! section 13. It is a self-contained sentinel suite: 8 integration tests and
//! 8 failure-mode tests covering `RingBuffer`, `KdTree`, `SpatialMap`, and
//! `BvhTree` against brute-force references on fixed dataset sizes.
//!
//! The canonical regression snapshots called out by section 13 live in the
//! sibling test files and are intentionally not duplicated here:
//!   - `kd_tree_snapshot.rs`     — 1000 points x 50 queries
//!   - `spatial_map_snapshot.rs` — 200 elements x 20 queries
//!   - `bvh_tree_snapshot.rs`    — 100 AABBs x 10 rays

use std::collections::VecDeque;

use acacia_collections::{
    Aabb, BvhTree, KdTree, OverflowPolicy, RingBuffer, SpatialMap, SpatialMapConfig,
};
use glam::Vec3;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// Deterministic seed used by every phase-gate test that needs an RNG. Re-using
/// a single constant keeps reruns bit-for-bit identical across machines.
const SEED: u64 = 0xACAC1A;

fn random_points(rng: &mut StdRng, n: usize, range: f32) -> Vec<Vec3> {
    (0..n)
        .map(|_| {
            Vec3::new(
                rng.random_range(-range..range),
                rng.random_range(-range..range),
                rng.random_range(-range..range),
            )
        })
        .collect()
}

fn random_aabbs(rng: &mut StdRng, n: usize, world: f32, min_half: f32, max_half: f32) -> Vec<Aabb> {
    (0..n)
        .map(|_| {
            let center = Vec3::new(
                rng.random_range(-world..world),
                rng.random_range(-world..world),
                rng.random_range(-world..world),
            );
            let half = Vec3::new(
                rng.random_range(min_half..max_half),
                rng.random_range(min_half..max_half),
                rng.random_range(min_half..max_half),
            );
            Aabb::from_center_half_extents(center, half)
        })
        .collect()
}

fn brute_force_nearest(points: &[Vec3], query: Vec3) -> (usize, f32) {
    let mut best = (0usize, f32::INFINITY);
    for (i, p) in points.iter().enumerate() {
        let d = (*p - query).length_squared();
        if d < best.1 {
            best = (i, d);
        }
    }
    best
}

fn brute_force_aabb_overlap(elements: &[Aabb], query: Aabb) -> Vec<usize> {
    let mut hits: Vec<usize> = elements
        .iter()
        .enumerate()
        .filter(|(_, a)| a.intersects(&query))
        .map(|(i, _)| i)
        .collect();
    hits.sort();
    hits
}

fn brute_force_sphere_overlap(elements: &[Aabb], center: Vec3, radius: f32) -> Vec<usize> {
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
fn ray_aabb_entry(aabb: &Aabb, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<f32> {
    let mut t_min: f32 = 0.0;
    let mut t_max: f32 = max_distance;
    for axis in 0..3 {
        let (o, d, mn, mx) = match axis {
            0 => (origin.x, direction.x, aabb.min.x, aabb.max.x),
            1 => (origin.y, direction.y, aabb.min.y, aabb.max.y),
            _ => (origin.z, direction.z, aabb.min.z, aabb.max.z),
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

/// Spec section 13 Integration Test #1: KdTree nearest against brute-force on
/// 10,000 points and 1,000 queries.
#[test]
fn integration_kd_tree_nearest_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let points = random_points(&mut rng, 10_000, 100.0);
    let tree = KdTree::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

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

/// Spec section 13 Integration Test #2: SpatialMap AABB-range parity against
/// brute force on 500 entities with 100 query AABBs.
#[test]
fn integration_spatial_map_aabb_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    // World range smaller than the default bounds (1024) so every element
    // stays inside the configured root.
    let entities = random_aabbs(&mut rng, 500, 50.0, 0.5, 2.5);
    let map: SpatialMap<usize> = SpatialMap::from_iter(
        SpatialMapConfig::default(),
        entities.iter().copied().zip(0..),
    );

    let queries = random_aabbs(&mut rng, 100, 50.0, 2.5, 7.5);
    for q in &queries {
        let mut got: Vec<usize> = map.query_aabb(*q).copied().collect();
        got.sort();
        let brute = brute_force_aabb_overlap(&entities, *q);
        assert_eq!(got, brute, "spatial_map AABB query mismatch on {:?}", q);
    }
}

/// Spec section 13 Integration Test #3: RingBuffer FIFO behaviour across 1000
/// push/pop operations with `OverwriteOldest`, validated step-by-step against
/// a `VecDeque` reference model.
#[test]
fn integration_ring_buffer_fifo_over_1000_ops() {
    const CAPACITY: usize = 16;
    let mut buf = RingBuffer::new(CAPACITY, OverflowPolicy::OverwriteOldest);
    let mut model: VecDeque<u32> = VecDeque::with_capacity(CAPACITY);
    let mut next_value: u32 = 0;
    let mut total_pushes = 0usize;
    let mut total_pops = 0usize;

    while total_pushes < 1000 {
        // Push 4 then pop 1: deterministic pattern that drives the buffer
        // through both the not-full and overwrite branches.
        for _ in 0..4 {
            if total_pushes >= 1000 {
                break;
            }
            let v = next_value;
            next_value += 1;
            total_pushes += 1;

            let actual = buf.push(v);
            let expected = if model.len() < CAPACITY {
                model.push_back(v);
                Ok(None)
            } else {
                let displaced = model.pop_front();
                model.push_back(v);
                Ok(displaced)
            };
            assert_eq!(
                actual, expected,
                "push divergence at push #{}",
                total_pushes
            );

            assert_eq!(buf.len(), model.len(), "len divergence after push");
            let actual_iter: Vec<u32> = buf.iter().copied().collect();
            let expected_iter: Vec<u32> = model.iter().copied().collect();
            assert_eq!(actual_iter, expected_iter, "iter divergence after push");
        }
        let actual = buf.pop();
        let expected = model.pop_front();
        assert_eq!(actual, expected, "pop divergence after pop #{}", total_pops);
        total_pops += 1;
        assert_eq!(buf.len(), model.len(), "len divergence after pop");
    }
}

/// Spec section 13 Integration Test #4: BvhTree AABB overlap parity against
/// brute force on 1,000 entities with 200 queries.
#[test]
fn integration_bvh_tree_aabb_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let entities = random_aabbs(&mut rng, 1_000, 200.0, 0.5, 5.0);
    let tree: BvhTree<usize> = BvhTree::build(entities.iter().copied().zip(0..));

    let queries = random_aabbs(&mut rng, 200, 200.0, 2.5, 30.0);
    for q in &queries {
        let mut got: Vec<usize> = tree.query_aabb(*q).copied().collect();
        got.sort();
        let brute = brute_force_aabb_overlap(&entities, *q);
        assert_eq!(got, brute, "bvh_tree AABB query mismatch on {:?}", q);
    }
}

/// Spec section 13 Integration Test #5: KdTree k-nearest (k=10) parity against
/// a brute-force sort on 5,000 points with 500 queries.
#[test]
fn integration_kd_tree_k_nearest_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let points = random_points(&mut rng, 5_000, 100.0);
    let tree = KdTree::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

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

        let got = tree.k_nearest(*q, k);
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

/// Spec section 13 Integration Test #6: SpatialMap sphere-query parity against
/// brute force on 2,000 entities and 50 random spheres.
#[test]
fn integration_spatial_map_sphere_brute_force_parity() {
    let mut rng = StdRng::seed_from_u64(SEED);
    let entities = random_aabbs(&mut rng, 2_000, 500.0, 0.5, 4.0);
    let map: SpatialMap<usize> = SpatialMap::from_iter(
        SpatialMapConfig::default(),
        entities.iter().copied().zip(0..),
    );

    for _ in 0..50 {
        let center = Vec3::new(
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

/// Spec section 13 Integration Test #7: BvhTree raycast ordering and
/// completeness on 500 boxes along +X, with 100 axis-aligned rays.
#[test]
fn integration_bvh_tree_raycast_ordering() {
    let entities: Vec<Aabb> = (0..500u32)
        .map(|i| {
            let x = i as f32 * 2.0;
            Aabb::from_min_max(Vec3::new(x, -0.5, -0.5), Vec3::new(x + 1.0, 0.5, 0.5))
        })
        .collect();
    let tree: BvhTree<u32> = BvhTree::build(
        entities
            .iter()
            .copied()
            .enumerate()
            .map(|(i, a)| (a, i as u32)),
    );

    let mut rng = StdRng::seed_from_u64(SEED);
    for _ in 0..100 {
        let oy = rng.random_range(-0.25..0.25);
        let oz = rng.random_range(-0.25..0.25);
        let ox = rng.random_range(-20.0..50.0);
        let max = rng.random_range(5.0..1100.0);
        let origin = Vec3::new(ox, oy, oz);

        let hits: Vec<_> = tree.raycast(origin, Vec3::X, max).collect();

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
            .filter_map(|(i, a)| ray_aabb_entry(a, origin, Vec3::X, max).map(|_| i as u32))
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

/// Spec section 13 Integration Test #8: RingBuffer overwrite policy on a
/// 128-slot buffer fed 256 values. Final buffer must hold values 128..256.
#[test]
fn integration_ring_buffer_overwrite_128_capacity() {
    let mut buf: RingBuffer<u64> = RingBuffer::new(128, OverflowPolicy::OverwriteOldest);
    for v in 0u64..256 {
        let _ = buf.push(v);
    }
    assert_eq!(buf.len(), 128);
    let contents: Vec<u64> = buf.iter().copied().collect();
    let expected: Vec<u64> = (128u64..256).collect();
    assert_eq!(contents, expected);
}

// =============================================================================
// Section 13 — Failure Mode Tests
// =============================================================================

/// Spec section 13 Failure Mode: RingBuffer push on a full Error-policy buffer
/// returns `Err(value)` without panicking.
#[test]
fn failure_ring_buffer_push_full_error_returns_err() {
    let mut buf: RingBuffer<u32> = RingBuffer::new(1, OverflowPolicy::Error);
    assert_eq!(buf.push(7), Ok(None));
    assert_eq!(buf.push(11), Err(11));
    assert_eq!(buf.len(), 1);
    assert_eq!(buf.front(), Some(&7));
}

/// Spec section 13 Failure Mode: KdTree::nearest on an empty tree returns
/// `None` without panicking.
#[test]
fn failure_kd_tree_nearest_on_empty_returns_none() {
    let tree: KdTree<u32> = KdTree::empty();
    assert!(tree.nearest(Vec3::new(1.0, 2.0, 3.0)).is_none());
}

/// Spec section 13 Failure Mode: KdTree::k_nearest with k = 0 returns an empty
/// result.
#[test]
fn failure_kd_tree_k_nearest_with_zero_returns_empty() {
    let tree = KdTree::build([(Vec3::ZERO, 0u32), (Vec3::X, 1), (Vec3::Y, 2), (Vec3::Z, 3)]);
    assert!(tree.k_nearest(Vec3::ZERO, 0).is_empty());
}

/// Spec section 13 Failure Mode: SpatialMap query with a zero-volume AABB
/// returns the element whose AABB contains the query point.
#[test]
fn failure_spatial_map_zero_volume_query_returns_contained() {
    let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
    let element = Aabb::from_min_max(Vec3::splat(-1.0), Vec3::splat(1.0));
    let _h = map.insert(element, 5);
    let point = Vec3::new(0.25, 0.0, -0.5);
    let degenerate = Aabb::from_min_max(point, point);
    let hits: Vec<u32> = map.query_aabb(degenerate).copied().collect();
    assert_eq!(hits, vec![5]);
}

/// Spec section 13 Failure Mode: SpatialMap insert with an AABB outside the
/// configured world bounds still succeeds; a query at that location finds it.
#[test]
fn failure_spatial_map_out_of_bounds_insert_succeeds() {
    let mut map: SpatialMap<u32> = SpatialMap::new(SpatialMapConfig::default());
    let center = Vec3::splat(10_000.0);
    let aabb = Aabb::from_center_half_extents(center, Vec3::splat(0.5));
    let _h = map.insert(aabb, 13);
    assert_eq!(map.len(), 1);
    let hits: Vec<u32> = map.query_aabb(aabb).copied().collect();
    assert_eq!(hits, vec![13]);
}

/// Spec section 13 Failure Mode: BvhTree::remove called twice on the same
/// handle returns `None` on the second call without panicking.
#[test]
fn failure_bvh_tree_remove_stale_handle_returns_none() {
    let mut tree: BvhTree<u32> = BvhTree::empty();
    let aabb = Aabb::from_min_max(Vec3::ZERO, Vec3::ONE);
    let h = tree.insert(aabb, 9);
    assert_eq!(tree.remove(h), Some(9));
    assert_eq!(tree.remove(h), None);
}

/// Spec section 13 Failure Mode: BvhTree::raycast with a zero-length direction
/// vector returns no hits without panicking.
#[test]
fn failure_bvh_tree_raycast_zero_length_direction_returns_empty() {
    let mut tree: BvhTree<u32> = BvhTree::empty();
    tree.insert(Aabb::from_min_max(Vec3::ZERO, Vec3::ONE), 1);
    let hits: Vec<_> = tree.raycast(Vec3::ZERO, Vec3::ZERO, 10.0).collect();
    assert!(hits.is_empty());
}

/// Spec section 13 Failure Mode: RingBuffer::pop on an empty buffer returns
/// `None` without panicking.
#[test]
fn failure_ring_buffer_pop_empty_returns_none() {
    let mut buf: RingBuffer<u32> = RingBuffer::new(4, OverflowPolicy::Error);
    assert_eq!(buf.pop(), None);
    assert!(buf.is_empty());
}
