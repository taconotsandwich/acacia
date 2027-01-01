use super::*;

#[test]
fn empty_tree_has_zero_len() {
    let tree: KdTree3D<u32> = KdTree3D::empty();
    assert_eq!(tree.len(), 0);
    assert!(tree.is_empty());
    assert!(tree.nearest(Vector3::ZERO).is_none());
    assert!(tree.k_nearest(Vector3::ZERO, 5).next().is_none());
    let mut out = Vec::new();
    let n = tree.within_radius_into(Vector3::ZERO, 100.0, &mut out);
    assert_eq!(n, 0);
    assert!(out.is_empty());
}

#[test]
fn within_radius_empty_and_negative_radius() {
    let empty: KdTree3D<u32> = KdTree3D::empty();
    assert_eq!(empty.within_radius(Vector3::ZERO, 1.0).count(), 0);

    let tree = KdTree3D::build([(Vector3::ZERO, 1u32)]);
    assert_eq!(tree.within_radius(Vector3::ZERO, -1.0).count(), 0);
    let mut out = Vec::new();
    assert_eq!(tree.within_radius_into(Vector3::ZERO, -1.0, &mut out), 0);
}

#[test]
fn within_radius_recurses_both_sides_of_split() {
    let tree = KdTree3D::build((0..7).map(|i| (Vector3::new(i as f32, 0.0, 0.0), i as u32)));
    let q = Vector3::new(5.0, 0.0, 0.0);

    let mut hits: Vec<u32> = tree.within_radius(q, 3.0).map(|r| *r.value).collect();
    hits.sort();
    assert!(hits.contains(&5));
    assert!(hits.contains(&3)); // point on the far side of the split, within radius

    let mut out = Vec::new();
    let n = tree.within_radius_into(q, 3.0, &mut out);
    assert_eq!(n, hits.len());
}

#[test]
fn k_nearest_replaces_in_bounded_heap() {
    let tree = KdTree3D::build((0..10).map(|i| (Vector3::new(i as f32, 0.0, 0.0), i as u32)));
    let got: Vec<_> = tree.k_nearest(Vector3::new(5.0, 0.0, 0.0), 3).collect();
    assert_eq!(got.len(), 3);
    let mut vals: Vec<u32> = got.iter().map(|r| *r.value).collect();
    vals.sort();
    assert_eq!(vals, vec![4, 5, 6]);
}

#[test]
fn build_from_empty_iter_equals_empty() {
    let tree: KdTree3D<u32> = KdTree3D::build(core::iter::empty());
    assert!(tree.is_empty());
    assert_eq!(tree.len(), 0);
    assert!(tree.nearest(Vector3::new(1.0, 2.0, 3.0)).is_none());
}

#[test]
fn single_point_nearest_returns_it() {
    let p = Vector3::new(1.0, 2.0, 3.0);
    let tree = KdTree3D::build([(p, 42u32)]);
    assert_eq!(tree.len(), 1);
    let r = tree.nearest(Vector3::ZERO).unwrap();
    assert_eq!(*r.value, 42);
    assert_eq!(r.position, p);
    assert!((r.distance_sq - p.length_squared()).abs() < 1e-6);
}

#[test]
fn single_point_k_nearest_one() {
    let p = Vector3::new(5.0, 0.0, 0.0);
    let tree = KdTree3D::build([(p, 7u32)]);
    let r: Vec<_> = tree.k_nearest(Vector3::ZERO, 1).collect();
    assert_eq!(r.len(), 1);
    assert_eq!(*r[0].value, 7);
}

#[test]
fn single_point_k_nearest_more_than_len() {
    let p = Vector3::new(5.0, 0.0, 0.0);
    let tree = KdTree3D::build([(p, 7u32)]);
    let r: Vec<_> = tree.k_nearest(Vector3::ZERO, 3).collect();
    assert_eq!(r.len(), 1);
}

#[test]
fn k_nearest_into_appends_by_distance() {
    let tree = KdTree3D::build((0..10).map(|i| (Vector3::new(i as f32, 0.0, 0.0), i as u32)));
    let first = tree.nearest(Vector3::new(9.0, 0.0, 0.0)).expect("a point");
    let mut out = vec![first];
    let n = tree.k_nearest_into(Vector3::new(5.2, 0.0, 0.0), 3, &mut out);
    assert_eq!(n, 3);
    assert_eq!(out.iter().map(|r| *r.value).collect::<Vec<_>>(), vec![9, 5, 6, 4]);
    assert_eq!(tree.k_nearest_into(Vector3::ZERO, 0, &mut out), 0);
    assert_eq!(out.len(), 4);
}

#[test]
fn k_nearest_past_the_tree_yields_every_point() {
    let tree = KdTree3D::build((0..4).map(|i| (Vector3::new(i as f32, 0.0, 0.0), i as u32)));
    let values: Vec<u32> = tree.k_nearest(Vector3::ZERO, usize::MAX).map(|r| *r.value).collect();
    assert_eq!(values, vec![0, 1, 2, 3]);
}

#[test]
fn empty_2d_tree_finds_nothing() {
    let tree: KdTree2D<u32> = KdTree2D::empty();
    assert_eq!(tree.len(), 0);
    assert!(tree.is_empty());
    assert!(tree.nearest(Vector2::ZERO).is_none());
    assert!(tree.k_nearest(Vector2::ZERO, 3).next().is_none());
    assert_eq!(tree.within_radius(Vector2::ZERO, 10.0).count(), 0);
}

#[test]
fn kd_tree_2d_matches_brute_force() {
    use rand::rngs::StdRng;
    use rand::{RngExt, SeedableRng};

    let mut rng = StdRng::seed_from_u64(0x2D_u64);
    let points: Vec<Vector2> = (0..300)
        .map(|_| Vector2::new(rng.random_range(-100.0..100.0), rng.random_range(-100.0..100.0)))
        .collect();
    let tree = KdTree2D::build(points.iter().copied().zip(0u32..));
    assert_eq!(tree.len(), points.len());
    assert!(!tree.is_empty());

    for _ in 0..40 {
        let q = Vector2::new(rng.random_range(-120.0..120.0), rng.random_range(-120.0..120.0));
        let mut by_distance: Vec<(f32, u32)> = points
            .iter()
            .zip(0u32..)
            .map(|(p, i)| (p.distance_squared(q), i))
            .collect();
        by_distance.sort_by(|a, b| a.0.total_cmp(&b.0));

        let nearest = tree.nearest(q).expect("tree is not empty");
        assert_eq!(*nearest.value, by_distance[0].1);
        assert_eq!(nearest.position, points[by_distance[0].1 as usize]);
        assert_eq!(nearest.distance_sq, by_distance[0].0);

        let k: Vec<u32> = tree.k_nearest(q, 5).map(|r| *r.value).collect();
        assert_eq!(k, by_distance[..5].iter().map(|(_, i)| *i).collect::<Vec<_>>());
        let mut out = vec![NearestResult2D {
            value: &u32::MAX,
            position: Vector2::ZERO,
            distance_sq: 0.0,
        }];
        assert_eq!(tree.k_nearest_into(q, 5, &mut out), 5);
        assert_eq!(*out[0].value, u32::MAX);
        assert_eq!(out[1..].iter().map(|r| *r.value).collect::<Vec<_>>(), k);

        let radius = 25.0;
        let mut within: Vec<u32> = tree.within_radius(q, radius).map(|r| *r.value).collect();
        within.sort();
        let mut brute: Vec<u32> = by_distance
            .iter()
            .filter(|(d2, _)| *d2 <= radius * radius)
            .map(|(_, i)| *i)
            .collect();
        brute.sort();
        assert_eq!(within, brute);
        let mut into = Vec::new();
        assert_eq!(tree.within_radius_into(q, radius, &mut into), brute.len());
        assert!(into.iter().all(|r| r.distance_sq == r.position.distance_squared(q)));
    }
}
