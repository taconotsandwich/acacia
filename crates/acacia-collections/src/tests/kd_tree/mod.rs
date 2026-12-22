use super::*;

#[test]
fn empty_tree_has_zero_len() {
    let tree: KdTree3D<u32> = KdTree3D::empty();
    assert_eq!(tree.len(), 0);
    assert!(tree.is_empty());
    assert!(tree.nearest(Vec3::ZERO).is_none());
    assert!(tree.k_nearest(Vec3::ZERO, 5).is_empty());
    let mut out = Vec::new();
    let n = tree.within_radius_into(Vec3::ZERO, 100.0, &mut out);
    assert_eq!(n, 0);
    assert!(out.is_empty());
}

#[test]
fn within_radius_empty_and_negative_radius() {
    let empty: KdTree3D<u32> = KdTree3D::empty();
    assert_eq!(empty.within_radius(Vec3::ZERO, 1.0).count(), 0);

    let tree = KdTree3D::build([(Vec3::ZERO, 1u32)]);
    assert_eq!(tree.within_radius(Vec3::ZERO, -1.0).count(), 0);
    let mut out = Vec::new();
    assert_eq!(tree.within_radius_into(Vec3::ZERO, -1.0, &mut out), 0);
}

#[test]
fn within_radius_recurses_both_sides_of_split() {
    let tree = KdTree3D::build((0..7).map(|i| (Vec3::new(i as f32, 0.0, 0.0), i as u32)));
    let q = Vec3::new(5.0, 0.0, 0.0);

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
    let tree = KdTree3D::build((0..10).map(|i| (Vec3::new(i as f32, 0.0, 0.0), i as u32)));
    let got = tree.k_nearest(Vec3::new(5.0, 0.0, 0.0), 3);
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
    assert!(tree.nearest(Vec3::new(1.0, 2.0, 3.0)).is_none());
}

#[test]
fn single_point_nearest_returns_it() {
    let p = Vec3::new(1.0, 2.0, 3.0);
    let tree = KdTree3D::build([(p, 42u32)]);
    assert_eq!(tree.len(), 1);
    let r = tree.nearest(Vec3::ZERO).unwrap();
    assert_eq!(*r.value, 42);
    assert_eq!(r.position, p);
    assert!((r.distance_sq - p.length_squared()).abs() < 1e-6);
}

#[test]
fn single_point_k_nearest_one() {
    let p = Vec3::new(5.0, 0.0, 0.0);
    let tree = KdTree3D::build([(p, 7u32)]);
    let r = tree.k_nearest(Vec3::ZERO, 1);
    assert_eq!(r.len(), 1);
    assert_eq!(*r[0].value, 7);
}

#[test]
fn single_point_k_nearest_more_than_len() {
    let p = Vec3::new(5.0, 0.0, 0.0);
    let tree = KdTree3D::build([(p, 7u32)]);
    let r = tree.k_nearest(Vec3::ZERO, 3);
    assert_eq!(r.len(), 1);
}
