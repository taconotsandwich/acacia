use crate::{Circle, Vector2};

#[test]
fn contains_point_includes_the_edge() {
    let circle = Circle::new(Vector2::new(0.0, 1.0), 2.0);
    assert_eq!(circle.center, Vector2::new(0.0, 1.0));
    assert_eq!(circle.radius, 2.0);
    assert!(circle.contains_point(Vector2::new(1.0, 2.0)));
    assert!(circle.contains_point(Vector2::new(0.0, 3.0)));
    assert!(!circle.contains_point(Vector2::new(0.0, 3.1)));
}

#[test]
fn closest_point_clamps_to_the_edge_from_outside() {
    let circle = Circle::new(Vector2::new(0.0, 1.0), 2.0);
    assert_eq!(circle.closest_point(Vector2::new(10.0, 1.0)), Vector2::new(2.0, 1.0));
    assert_eq!(circle.closest_point(Vector2::new(0.5, 0.5)), Vector2::new(0.5, 0.5));
    assert_eq!(circle.closest_point(Vector2::new(0.0, 3.0)), Vector2::new(0.0, 3.0));
}
