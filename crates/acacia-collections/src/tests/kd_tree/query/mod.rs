use super::*;
use crate::kd_tree::{KdTree3D, NearestResult3D};
use acacia_core::Vector3;

fn small_tree() -> KdTree3D<u32> {
    KdTree3D::build([
        (Vector3::new(0.0, 0.0, 0.0), 0u32),
        (Vector3::new(1.0, 0.0, 0.0), 1),
        (Vector3::new(0.0, 1.0, 0.0), 2),
        (Vector3::new(0.0, 0.0, 1.0), 3),
        (Vector3::new(5.0, 5.0, 5.0), 4),
    ])
}

#[test]
fn k_zero_returns_empty() {
    let tree = small_tree();
    assert!(tree.k_nearest(Vector3::ZERO, 0).next().is_none());
}

#[test]
fn k_nearest_orders_ascending() {
    let tree = small_tree();
    let r: Vec<_> = tree.k_nearest(Vector3::ZERO, 3).collect();
    assert_eq!(r.len(), 3);
    let d: Vec<f32> = r.iter().map(|x| x.distance_sq).collect();
    assert!(d[0] <= d[1] && d[1] <= d[2]);
    assert_eq!(*r[0].value, 0);
}

#[test]
fn within_radius_zero_returns_only_query_position() {
    let p = Vector3::new(2.0, 3.0, 4.0);
    let tree = KdTree3D::build([
        (p, 1u32),
        (Vector3::new(2.0, 3.0, 4.001), 2),
        (Vector3::new(0.0, 0.0, 0.0), 3),
    ]);
    let mut out = Vec::new();
    let n = tree.within_radius_into(p, 0.0, &mut out);
    assert_eq!(n, 1);
    assert_eq!(*out[0].value, 1);
}

#[test]
fn within_radius_into_is_append_mode() {
    let tree = small_tree();
    let stash = NearestResult3D {
        value: &99u32,
        position: Vector3::ZERO,
        distance_sq: 0.0,
    };
    let mut out = vec![stash.clone()];
    let n = tree.within_radius_into(Vector3::ZERO, 0.5, &mut out);
    assert_eq!(n, 1);
    assert_eq!(out.len(), 2);
    assert_eq!(*out[0].value, 99);
    assert_eq!(*out[1].value, 0);
}

#[test]
fn within_radius_iter_collects_all_within() {
    let tree = small_tree();
    let mut vals: Vec<u32> = tree.within_radius(Vector3::ZERO, 1.01).map(|r| *r.value).collect();
    vals.sort();
    assert_eq!(vals, vec![0, 1, 2, 3]);
}

use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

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

#[test]
fn nearest_matches_brute_force_on_random_points() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64);
    let points = random_points(&mut rng, 10_000, 100.0);
    let tree = KdTree3D::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

    let queries = random_points(&mut rng, 1_000, 120.0);
    for q in &queries {
        let bf = brute_force_nearest(&points, *q);
        let got = tree.nearest(*q).unwrap();
        assert!(
            (got.distance_sq - bf.1).abs() <= 1e-4_f32.max(bf.1 * 1e-6),
            "distance mismatch at query {:?}: tree={} brute={}",
            q,
            got.distance_sq,
            bf.1
        );
    }
}

#[test]
fn k_nearest_matches_brute_force_on_random_points() {
    let mut rng = StdRng::seed_from_u64(0xACAC1A_u64 ^ 0xBEEF);
    let points = random_points(&mut rng, 5_000, 100.0);
    let tree = KdTree3D::build(points.iter().copied().enumerate().map(|(i, p)| (p, i)));

    let queries = random_points(&mut rng, 500, 120.0);
    let k = 10;
    for q in &queries {
        let mut bf: Vec<f32> = points.iter().map(|p| (*p - *q).length_squared()).collect();
        bf.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let bf_top: Vec<f32> = bf.into_iter().take(k).collect();

        let got: Vec<_> = tree.k_nearest(*q, k).collect();
        assert_eq!(got.len(), k);
        let got_d: Vec<f32> = got.iter().map(|r| r.distance_sq).collect();
        for i in 0..k {
            let tol = 1e-4_f32.max(bf_top[i] * 1e-6);
            assert!(
                (got_d[i] - bf_top[i]).abs() <= tol,
                "k-nearest distance mismatch at position {} for query {:?}: tree={} brute={}",
                i,
                q,
                got_d[i],
                bf_top[i]
            );
        }
    }
}
