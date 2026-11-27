use super::*;

#[test]
fn from_waypoints_sums_segment_lengths_and_matches_the_goal() {
    let end = Vec2::new(3.0, 4.0);
    let path = NavPath2D::from_waypoints(vec![Vec2::ZERO, end], end);

    assert_eq!(path.waypoints(), &[Vec2::ZERO, end]);
    assert!((path.total_length() - 5.0).abs() < 1e-5);
    assert!(path.is_complete());

    let partial = NavPath2D::from_waypoints(vec![Vec2::ZERO, end], Vec2::new(9.0, 9.0));
    assert!(!partial.is_complete());
}
