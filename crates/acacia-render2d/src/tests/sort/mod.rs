use super::*;

#[test]
fn parallax_default_scroll_factor_is_one_one() {
    let p = ParallaxLayer::default();
    assert_eq!(p.scroll_factor, Vec2::ONE);
}

#[test]
fn iso_projection_default_axis_is_unit_diagonal() {
    let p = IsometricProjection::default();
    assert_eq!(p.axis, Vec2::ONE);
}

#[test]
fn iso_projection_default_matches_x_plus_y() {
    let p = IsometricProjection::default();
    assert_eq!(p.project(Vec2::new(3.0, 5.0)), 8.0);
}

#[test]
fn iso_projection_45_degrees_gives_proportional_to_x_plus_y() {
    let p = IsometricProjection::from_angle_degrees(45.0);
    let result = p.project(Vec2::new(3.0, 5.0));
    // Legacy formula gives 8.0; 45-degree unit projection is 8.0 / sqrt(2).
    let expected = 8.0 * std::f32::consts::FRAC_1_SQRT_2;
    assert!((result - expected).abs() < 1e-6, "expected {expected}, got {result}");
}

#[test]
fn iso_projection_30_degrees_emphasises_x_more_than_y() {
    let p = IsometricProjection::from_angle_degrees(30.0);
    let proj_x = p.project(Vec2::new(1.0, 0.0));
    let proj_y = p.project(Vec2::new(0.0, 1.0));
    let expected_cos = 30_f32.to_radians().cos();
    let expected_sin = 30_f32.to_radians().sin();
    assert!(
        (proj_x - expected_cos).abs() < 1e-6,
        "x-proj mismatch: {proj_x} vs {expected_cos}"
    );
    assert!(
        (proj_y - expected_sin).abs() < 1e-6,
        "y-proj mismatch: {proj_y} vs {expected_sin}"
    );
}
