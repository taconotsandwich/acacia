use std::fmt::Debug;

use super::*;

/// The setter `set` refuses its value with `error` and leaves `start` as it
/// was.
#[track_caller]
fn refuses<C: Clone + PartialEq + Debug>(
    start: &C,
    error: Light2DError,
    set: impl FnOnce(&mut C) -> Result<(), Light2DError>,
) {
    let mut target = start.clone();
    assert_eq!(set(&mut target), Err(error));
    assert_eq!(&target, start);
}

/// The color and intensity rules every light kind has.
macro_rules! assert_shared_light_rules {
    ($light:ty) => {{
        let start = <$light>::default();
        for bad in [
            Color::new(1.1, 0.0, 0.0, 1.0),
            Color::new(0.0, f32::NAN, 0.0, 1.0),
            Color::new(0.0, 0.0, -0.1, 1.0),
        ] {
            refuses(&start, Light2DError::ColorOutOfRange, |light| light.set_color(bad));
        }
        for bad in [-0.1, f32::NAN, f32::INFINITY] {
            refuses(&start, Light2DError::IntensityOutOfRange, |light| {
                light.set_intensity(bad)
            });
        }

        let mut light = start;
        light.set_color(Color::new(1.0, 0.5, 0.0, 7.0)).unwrap();
        light.set_intensity(0.0).unwrap();
        assert_eq!(light.color(), Color::new(1.0, 0.5, 0.0, 1.0));
        assert_eq!(light.intensity(), 0.0);
        let built = <$light>::default()
            .with_color(Color::new(1.0, 0.5, 0.0, 1.0))
            .and_then(|light| light.with_intensity(0.0));
        assert_eq!(built, Ok(light));
    }};
}

#[test]
fn every_light_refuses_a_bad_color_or_intensity() {
    assert_shared_light_rules!(PointLight2D);
    assert_shared_light_rules!(SpotLight2D);
    assert_shared_light_rules!(DirectionalLight2D);
    assert_shared_light_rules!(AmbientLight);
}

#[test]
fn a_point_light_needs_a_positive_radius_and_falloff() {
    let start = PointLight2D::default();
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        refuses(&start, Light2DError::RadiusOutOfRange, |light| light.set_radius(bad));
        refuses(&start, Light2DError::FalloffOutOfRange, |light| light.set_falloff(bad));
    }
    let light = start
        .with_radius(0.01)
        .and_then(|light| light.with_falloff(0.5))
        .unwrap();
    assert_eq!((light.radius(), light.falloff()), (0.01, 0.5));
}

#[test]
fn a_point_light_validates_dither_and_sets_falloff_bands() {
    let start = PointLight2D::default();
    assert_eq!((start.falloff_bands(), start.dither()), (0, 0.0));
    for bad in [-0.1, 1.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        refuses(&start, Light2DError::DitherOutOfRange, |light| light.set_dither(bad));
    }
    let mut light = start.clone();
    light.set_falloff_bands(4);
    light.set_dither(0.75).unwrap();
    assert_eq!((light.falloff_bands(), light.dither()), (4, 0.75));
    light.set_dither(0.0).unwrap();
    assert_eq!(light.dither(), 0.0);
    light.set_dither(1.0).unwrap();
    assert_eq!(light.dither(), 1.0);
    let built = start.with_falloff_bands(4).with_dither(1.0).unwrap();
    assert_eq!(built, light);
}

#[test]
fn a_point_light_validates_shadow_parameters_and_toggles_casts_shadows() {
    let start = PointLight2D::default();
    assert_eq!(
        (start.casts_shadows(), start.shadow_strength(), start.shadow_softness()),
        (true, 1.0, 0.0)
    );
    for bad in [-0.1, 1.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        refuses(&start, Light2DError::ShadowStrengthOutOfRange, |light| {
            light.set_shadow_strength(bad)
        });
        refuses(&start, Light2DError::ShadowSoftnessOutOfRange, |light| {
            light.set_shadow_softness(bad)
        });
    }
    let mut light = start.clone();
    light.set_casts_shadows(false);
    light.set_shadow_strength(0.5).unwrap();
    light.set_shadow_softness(0.25).unwrap();
    assert_eq!(
        (light.casts_shadows(), light.shadow_strength(), light.shadow_softness()),
        (false, 0.5, 0.25)
    );
    light.set_shadow_strength(0.0).unwrap();
    light.set_shadow_softness(1.0).unwrap();
    assert_eq!((light.shadow_strength(), light.shadow_softness()), (0.0, 1.0));
    let built = start
        .with_casts_shadows(false)
        .with_shadow_strength(0.0)
        .and_then(|light| light.with_shadow_softness(1.0))
        .unwrap();
    assert_eq!(built, light);
}

#[test]
fn a_spot_light_validates_radius_falloff_angles_dither_and_shadows() {
    let start = SpotLight2D::default();
    assert_eq!(
        (
            start.radius(),
            start.falloff(),
            start.inner_angle(),
            start.outer_angle(),
            start.falloff_bands(),
            start.dither(),
            start.casts_shadows(),
            start.shadow_strength(),
            start.shadow_softness(),
        ),
        (5.0, 1.0, 0.3491, std::f32::consts::FRAC_PI_6, 0, 0.0, true, 1.0, 0.0)
    );

    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        refuses(&start, Light2DError::RadiusOutOfRange, |light| light.set_radius(bad));
        refuses(&start, Light2DError::FalloffOutOfRange, |light| light.set_falloff(bad));
    }
    for bad in [
        -0.01,
        std::f32::consts::PI + 0.01,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        refuses(&start, Light2DError::SpotAngleOutOfRange, |light| {
            light.set_inner_angle(bad)
        });
        refuses(&start, Light2DError::SpotAngleOutOfRange, |light| {
            light.set_outer_angle(bad)
        });
    }
    refuses(&start, Light2DError::InnerAngleExceedsOuter, |light| {
        light.set_inner_angle(start.outer_angle() + 0.01)
    });
    refuses(&start, Light2DError::InnerAngleExceedsOuter, |light| {
        light.set_outer_angle(start.inner_angle() - 0.01)
    });
    for bad in [-0.1, 1.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        refuses(&start, Light2DError::DitherOutOfRange, |light| light.set_dither(bad));
        refuses(&start, Light2DError::ShadowStrengthOutOfRange, |light| {
            light.set_shadow_strength(bad)
        });
        refuses(&start, Light2DError::ShadowSoftnessOutOfRange, |light| {
            light.set_shadow_softness(bad)
        });
    }

    let mut light = start.clone();
    light.set_radius(12.0).unwrap();
    light.set_falloff(2.0).unwrap();
    light.set_outer_angle(std::f32::consts::PI).unwrap();
    light.set_inner_angle(std::f32::consts::PI).unwrap();
    light.set_inner_angle(0.0).unwrap();
    light.set_outer_angle(0.0).unwrap();
    light.set_outer_angle(1.0).unwrap();
    light.set_inner_angle(0.4).unwrap();
    light.set_falloff_bands(3);
    light.set_dither(0.5).unwrap();
    light.set_casts_shadows(false);
    light.set_shadow_strength(0.25).unwrap();
    light.set_shadow_softness(0.75).unwrap();

    let built = start
        .with_radius(12.0)
        .and_then(|l| l.with_falloff(2.0))
        .and_then(|l| l.with_outer_angle(1.0))
        .and_then(|l| l.with_inner_angle(0.4))
        .map(|l| l.with_falloff_bands(3))
        .and_then(|l| l.with_dither(0.5))
        .map(|l| l.with_casts_shadows(false))
        .and_then(|l| l.with_shadow_strength(0.25))
        .and_then(|l| l.with_shadow_softness(0.75))
        .unwrap();
    assert_eq!(built, light);
}

#[test]
fn a_directional_light_needs_a_direction_it_can_normalize() {
    let start = DirectionalLight2D::default();
    for bad in [
        Vec2::ZERO,
        Vec2::new(f32::MAX, f32::MAX),
        Vec2::new(f32::NAN, 1.0),
        Vec2::new(1.0, f32::INFINITY),
    ] {
        refuses(&start, Light2DError::DirectionOutOfRange, |light| {
            light.set_direction(bad)
        });
    }
    let light = start.with_direction(Vec2::new(1.0e-3, 0.0)).unwrap();
    assert_eq!(light.direction(), Vec2::new(1.0e-3, 0.0));
}

#[test]
fn a_shadow_caster_refuses_non_finite_points_and_keeps_its_shape() {
    let start = ShadowCaster::default().with_shape(vec![Vec2::ZERO, Vec2::X]).unwrap();
    for bad in [
        vec![Vec2::new(f32::NAN, 0.0)],
        vec![Vec2::ZERO, Vec2::new(0.0, f32::INFINITY)],
        vec![Vec2::new(f32::NEG_INFINITY, 1.0)],
    ] {
        refuses(&start, Light2DError::ShapeOutOfRange, |caster| caster.set_shape(bad));
    }
    let mut caster = start;
    caster.set_shape(Vec::new()).unwrap();
    assert!(caster.shape().is_empty());
}
