use glam::Vec2;

use crate::Circle;

#[test]
fn contains_point_includes_the_edge() {
    let circle = Circle::new(Vec2::new(0.0, 1.0), 2.0);
    assert_eq!(circle.center, Vec2::new(0.0, 1.0));
    assert_eq!(circle.radius, 2.0);
    assert!(circle.contains_point(Vec2::new(1.0, 2.0)));
    assert!(circle.contains_point(Vec2::new(0.0, 3.0)));
    assert!(!circle.contains_point(Vec2::new(0.0, 3.1)));
}

#[test]
fn closest_point_clamps_to_the_edge_from_outside() {
    let circle = Circle::new(Vec2::new(0.0, 1.0), 2.0);
    assert_eq!(circle.closest_point(Vec2::new(10.0, 1.0)), Vec2::new(2.0, 1.0));
    assert_eq!(circle.closest_point(Vec2::new(0.5, 0.5)), Vec2::new(0.5, 0.5));
    assert_eq!(circle.closest_point(Vec2::new(0.0, 3.0)), Vec2::new(0.0, 3.0));
}
