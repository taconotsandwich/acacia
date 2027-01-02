use super::*;

#[test]
fn parallax_default_scroll_factor_is_one_one() {
    let p = ParallaxLayer::default();
    assert_eq!(p.scroll_factor(), Vector2::ONE);
    assert_eq!(p.repeat_size(), Vector2::ZERO);
    assert_eq!(p.autoscroll(), Vector2::ZERO);
    assert_eq!(p.clock(), acacia_core::ClockId::GAME);
}

#[test]
fn parallax_checked_setters_and_builders_validate_all_fields() {
    let mut layer = ParallaxLayer::default()
        .with_scroll_factor(Vector2::new(0.25, 1.5))
        .unwrap()
        .with_repeat_size(Vector2::new(128.0, 0.0))
        .unwrap()
        .with_autoscroll(Vector2::new(-8.0, 4.0))
        .unwrap()
        .with_clock(acacia_core::ClockId::REAL);

    assert_eq!(layer.scroll_factor(), Vector2::new(0.25, 1.5));
    assert_eq!(layer.repeat_size(), Vector2::new(128.0, 0.0));
    assert_eq!(layer.autoscroll(), Vector2::new(-8.0, 4.0));
    assert_eq!(layer.clock(), acacia_core::ClockId::REAL);

    assert_eq!(
        layer.set_scroll_factor(Vector2::new(f32::NAN, 1.0)),
        Err(ParallaxLayerError::ScrollFactorOutOfRange)
    );
    assert_eq!(
        layer.set_scroll_factor(Vector2::new(1.0, f32::INFINITY)),
        Err(ParallaxLayerError::ScrollFactorOutOfRange)
    );
    assert_eq!(
        layer.set_repeat_size(Vector2::new(-0.001, 0.0)),
        Err(ParallaxLayerError::RepeatSizeOutOfRange)
    );
    assert_eq!(
        layer.set_repeat_size(Vector2::new(0.0, f32::NEG_INFINITY)),
        Err(ParallaxLayerError::RepeatSizeOutOfRange)
    );
    assert_eq!(
        layer.set_autoscroll(Vector2::new(f32::NAN, 0.0)),
        Err(ParallaxLayerError::AutoscrollOutOfRange)
    );
    assert_eq!(
        crate::engine::check_set_clock(&layer, ""),
        Err(ParallaxLayerError::InvalidClock)
    );
    assert_eq!(
        crate::engine::check_set_clock(&layer, " game"),
        Err(ParallaxLayerError::InvalidClock)
    );
    assert_eq!(
        crate::engine::check_set_clock(&layer, &"a".repeat(65)),
        Err(ParallaxLayerError::InvalidClock)
    );

    // Rejected writes leave previous values intact.
    assert_eq!(layer.scroll_factor(), Vector2::new(0.25, 1.5));
    assert_eq!(layer.repeat_size(), Vector2::new(128.0, 0.0));
    assert_eq!(layer.autoscroll(), Vector2::new(-8.0, 4.0));
    assert_eq!(layer.clock(), acacia_core::ClockId::REAL);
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
        asset_type: Some("acacia.render.renderer2d".to_owned()),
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

#[test]
fn a_2d_renderer_applies_the_pixels_per_unit_it_sets_and_only_a_positive_one() {
    use crate::units::PixelsPerUnit;
    use acacia_binary::{Table, Value};
    let config = |settings: Table| AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer2d".to_owned()),
        rendering_path: None,
        settings,
        features: Vec::new(),
        drawn_pass_tags: Vec::new(),
    };
    let ppu = |value: f64| Table::from([("pixels_per_unit".to_owned(), Value::Float(value))]);
    let mut world = World::new();

    apply_sort_settings(&mut world, &config(Table::new()));
    assert!(world.get_resource::<PixelsPerUnit>().is_none());

    apply_sort_settings(&mut world, &config(ppu(16.0)));
    assert_eq!(
        world.get_resource::<PixelsPerUnit>().map(|r| *r),
        Some(PixelsPerUnit::new(16.0))
    );

    for refused in [ppu(0.0), ppu(-16.0), ppu(f64::NAN), ppu(f64::INFINITY)] {
        apply_sort_settings(&mut world, &config(refused));
        assert_eq!(
            world.get_resource::<PixelsPerUnit>().map(|r| *r),
            Some(PixelsPerUnit::new(16.0))
        );
    }
}

#[test]
fn a_2d_renderer_applies_the_pixel_snap_mode_and_upscale_filter_it_sets_and_only_valid_ones() {
    use crate::camera2d::{PixelPerfectDefaults, PixelSnapMode, PixelUpscaleFilter};
    use acacia_binary::{Table, Value};

    let config = |settings: Table| AcaciaRendererConfig {
        asset_type: Some("acacia.render.renderer2d".to_owned()),
        rendering_path: None,
        settings,
        features: Vec::new(),
        drawn_pass_tags: Vec::new(),
    };
    let mut world = World::new();

    apply_sort_settings(&mut world, &config(Table::new()));
    assert!(world.get_resource::<PixelPerfectDefaults>().is_none());

    apply_sort_settings(
        &mut world,
        &config(Table::from([("pixel_snap_mode".to_owned(), Value::Integer(2))])),
    );
    assert_eq!(
        world.get_resource::<PixelPerfectDefaults>().map(|r| *r),
        Some(PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Vertex,
            upscale_filter: PixelUpscaleFilter::Nearest,
        })
    );

    // Setting only upscale_filter preserves the already applied pixel_snap_mode.
    apply_sort_settings(
        &mut world,
        &config(Table::from([("upscale_filter".to_owned(), Value::Integer(1))])),
    );
    assert_eq!(
        world.get_resource::<PixelPerfectDefaults>().map(|r| *r),
        Some(PixelPerfectDefaults {
            pixel_snap_mode: PixelSnapMode::Vertex,
            upscale_filter: PixelUpscaleFilter::SharpBilinear,
        })
    );

    for refused in [
        Table::from([("pixel_snap_mode".to_owned(), Value::Integer(-1))]),
        Table::from([("pixel_snap_mode".to_owned(), Value::Integer(3))]),
        Table::from([("pixel_snap_mode".to_owned(), Value::Integer(255))]),
        Table::from([("upscale_filter".to_owned(), Value::Integer(-1))]),
        Table::from([("upscale_filter".to_owned(), Value::Integer(3))]),
        Table::from([("upscale_filter".to_owned(), Value::Integer(255))]),
        Table::from([("pixel_snap_mode".to_owned(), Value::String("Vertex".to_owned()))]),
    ] {
        apply_sort_settings(&mut world, &config(refused));
        assert_eq!(
            world.get_resource::<PixelPerfectDefaults>().map(|r| *r),
            Some(PixelPerfectDefaults {
                pixel_snap_mode: PixelSnapMode::Vertex,
                upscale_filter: PixelUpscaleFilter::SharpBilinear,
            })
        );
    }
}
