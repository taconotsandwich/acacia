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

#[test]
fn a_2d_renderer_applies_the_isometric_angle_it_sets_and_only_a_valid_one() {
    use acacia_binary::{Table, Value};
    let config = |settings: Table| AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer2DAsset".to_owned()),
        rendering_path: None,
        settings,
        features: Vec::new(),
        drawn_pass_tags: Vec::new(),
    };
    let angle = |degrees: f64| Table::from([("isometric_angle".to_owned(), Value::Float(degrees))]);
    let mut world = World::new();

    apply_sort_settings(&mut world, &config(Table::new()));
    assert!(world.get_resource::<IsometricProjection>().is_none());

    apply_sort_settings(&mut world, &config(angle(60.0)));
    assert_eq!(
        world.resource::<IsometricProjection>().axis,
        IsometricProjection::from_angle_degrees(60.0).axis
    );

    for refused in [
        angle(91.0),
        angle(-1.0),
        Table::from([("mystery".to_owned(), Value::Boolean(true))]),
    ] {
        apply_sort_settings(&mut world, &config(refused));
        assert_eq!(
            world.resource::<IsometricProjection>().axis,
            IsometricProjection::from_angle_degrees(60.0).axis
        );
    }
}
