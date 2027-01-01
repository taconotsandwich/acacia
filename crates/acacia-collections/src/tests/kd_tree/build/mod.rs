use crate::kd_tree::KdTree3D;
use acacia_core::Vector3;

#[test]
fn build_two_points_does_not_panic() {
    let tree = KdTree3D::build([(Vector3::new(0.0, 0.0, 0.0), 1u32), (Vector3::new(1.0, 0.0, 0.0), 2)]);
    assert_eq!(tree.len(), 2);
}

#[test]
fn build_collinear_points_does_not_panic() {
    let pts: Vec<(Vector3, u32)> = (0..10).map(|i| (Vector3::new(i as f32, 0.0, 0.0), i as u32)).collect();
    let tree = KdTree3D::build(pts);
    assert_eq!(tree.len(), 10);
    let r = tree.nearest(Vector3::new(4.2, 0.0, 0.0)).unwrap();
    assert_eq!(*r.value, 4);
}

#[test]
fn build_all_duplicate_points_does_not_panic() {
    let p = Vector3::new(2.0, 3.0, 4.0);
    let pts: Vec<(Vector3, u32)> = (0..16).map(|i| (p, i)).collect();
    let tree = KdTree3D::build(pts);
    assert_eq!(tree.len(), 16);
    let r = tree.nearest(Vector3::ZERO).unwrap();
    assert_eq!(r.position, p);
}
