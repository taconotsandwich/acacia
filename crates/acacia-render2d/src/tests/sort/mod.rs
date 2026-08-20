use super::*;

#[test]
fn default_sort_layers_match_spec() {
    let s = SortLayers::defaults();
    assert_eq!(s.0, vec!["Default".to_string(), "UI".to_string()]);
    assert_eq!(s.name(0), Some("Default"));
    assert_eq!(s.name(1), Some("UI"));
    assert_eq!(s.name(2), None);
}

#[test]
fn parallax_default_scroll_factor_is_one_one() {
    let p = ParallaxLayer::default();
    assert_eq!(p.scroll_factor, Vec2::ONE);
}

#[test]
fn index_of_returns_layer_index() {
    let s = SortLayers::defaults();
    assert_eq!(s.index_of("Default"), Some(0));
    assert_eq!(s.index_of("UI"), Some(1));
}

#[test]
fn index_of_returns_none_for_unknown_name() {
    let s = SortLayers::defaults();
    assert_eq!(s.index_of("missing"), None);
    assert_eq!(s.index_of(""), None);
}

#[test]
fn try_index_of_errors_on_miss() {
    let s = SortLayers::defaults();
    assert!(s.try_index_of("Default").is_ok());
    let err = s.try_index_of("missing").unwrap_err();
    assert_eq!(err.name, "missing");
}

#[test]
fn lookup_or_warn_returns_zero_on_miss() {
    let s = SortLayers::defaults();
    assert_eq!(s.lookup_or_warn("Default"), 0);
    assert_eq!(s.lookup_or_warn("UI"), 1);
    assert_eq!(s.lookup_or_warn("typo"), 0);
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
    assert!(
        (result - expected).abs() < 1e-6,
        "expected {expected}, got {result}"
    );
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
