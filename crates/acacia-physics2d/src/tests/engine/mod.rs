use super::*;

#[test]
fn edge_shape_needs_two_finite_points() {
    assert_eq!(EDGE_MIN_POINTS, 2);
    assert!(!is_valid_edge(&[]));
    assert!(!is_valid_edge(&[Vec2::ZERO]));
    assert!(is_valid_edge(&[Vec2::ZERO, Vec2::X]));
    assert!(is_valid_edge(&[Vec2::ZERO, Vec2::X, Vec2::ONE]));
    assert!(!is_valid_edge(&[Vec2::ZERO, Vec2::new(f32::NAN, 0.0)]));
    assert!(!is_valid_edge(&[Vec2::ZERO, Vec2::X, Vec2::new(0.0, f32::INFINITY)]));
}
