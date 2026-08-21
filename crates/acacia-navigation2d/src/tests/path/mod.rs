use super::*;
use glam::Vec3;

#[test]
fn projects_xz_waypoints_and_recomputes_length() {
    let path = NavPath2D::from(NavPath3D::new(
        vec![Vec3::ZERO, Vec3::new(3.0, 12.0, 4.0)],
        true,
        13.0,
    ));

    assert_eq!(path.waypoints(), &[Vec2::ZERO, Vec2::new(3.0, 4.0)]);
    assert!((path.total_length() - 5.0).abs() < 1e-5);
    assert!(path.is_complete());
}
