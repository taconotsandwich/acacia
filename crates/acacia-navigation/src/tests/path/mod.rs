use glam::{Vec2, Vec3};

use super::*;

#[test]
fn empty_path_is_empty_and_zero_length() {
    let path = NavPath::<Vec3>::empty();
    assert!(path.is_empty());
    assert!(path.waypoints().is_empty());
    assert!((path.total_length() - 0.0).abs() < f32::EPSILON);
    assert!(!path.is_complete());
}

#[test]
fn from_waypoints_2d_sums_segment_lengths_and_matches_goal() {
    let end = Vec2::new(3.0, 4.0);
    let path = NavPath::from_waypoints(vec![Vec2::ZERO, end], end);

    assert_eq!(path.waypoints(), &[Vec2::ZERO, end]);
    assert!((path.total_length() - 5.0).abs() < 1e-5);
    assert!(path.is_complete());

    let partial = NavPath::from_waypoints(vec![Vec2::ZERO, end], Vec2::new(9.0, 9.0));
    assert!(!partial.is_complete());
}

#[test]
fn from_waypoints_3d_computes_length_and_completion() {
    let points = vec![Vec3::ZERO, Vec3::new(3.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 4.0)];
    let path = NavPath::from_waypoints(points.clone(), points[2]);
    assert!((path.total_length() - 7.0).abs() < 1e-5);
    assert!(path.is_complete());

    let partial = NavPath::from_waypoints(points, Vec3::new(5.0, 0.0, 5.0));
    assert!(!partial.is_complete());
}
