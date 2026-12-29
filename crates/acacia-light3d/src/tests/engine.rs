use std::f32::consts::PI;
use std::fmt::Debug;

use super::*;

/// The setter `set` refuses its value with `error` and leaves `start` as it
/// was.
#[track_caller]
fn refuses<C: Clone + PartialEq + Debug>(
    start: &C,
    error: Light3DError,
    set: impl FnOnce(&mut C) -> Result<(), Light3DError>,
) {
    let mut target = start.clone();
    assert_eq!(set(&mut target), Err(error));
    assert_eq!(&target, start);
}

/// The color, intensity and shadow resolution rules every light kind has.
macro_rules! assert_shared_light_rules {
    ($light:ty) => {{
        let start = <$light>::default();
        for bad in [
            Color::new(1.1, 0.0, 0.0, 1.0),
            Color::new(0.0, -0.1, 0.0, 1.0),
            Color::new(0.0, 0.0, f32::NAN, 1.0),
        ] {
            refuses(&start, Light3DError::ColorOutOfRange, |light| light.set_color(bad));
        }
        for bad in [-0.1, f32::NAN, f32::INFINITY] {
            refuses(&start, Light3DError::IntensityOutOfRange, |light| {
                light.set_intensity(bad)
            });
        }
        refuses(&start, Light3DError::ShadowResolutionOutOfRange, |light| {
            light.set_shadow_resolution(0)
        });

        let mut light = start;
        light.set_color(Color::new(1.0, 0.5, 0.0, 7.0)).unwrap();
        light.set_intensity(0.0).unwrap();
        light.set_shadow_resolution(1).unwrap();
        assert_eq!(light.color(), Color::new(1.0, 0.5, 0.0, 1.0));
        assert_eq!(light.intensity(), 0.0);
        assert_eq!(light.shadow_resolution(), 1);
        let built = <$light>::default()
            .with_color(Color::new(1.0, 0.5, 0.0, 1.0))
            .and_then(|light| light.with_intensity(0.0))
            .and_then(|light| light.with_shadow_resolution(1));
        assert_eq!(built, Ok(light));
    }};
}

#[test]
fn every_light_refuses_a_bad_color_intensity_or_shadow_resolution() {
    assert_shared_light_rules!(DirectionalLight3D);
    assert_shared_light_rules!(PointLight3D);
    assert_shared_light_rules!(SpotLight3D);
    assert_shared_light_rules!(RectLight);
    assert_shared_light_rules!(DiscLight);
}

#[test]
fn a_directional_light_is_at_most_half_a_turn_wide() {
    let start = DirectionalLight3D::default();
    for bad in [-0.1, 180.1, f32::NAN] {
        refuses(&start, Light3DError::AngularDiameterOutOfRange, |light| {
            light.set_angular_diameter(bad)
        });
    }
    for diameter in [0.0, 180.0] {
        let light = start.clone().with_angular_diameter(diameter).unwrap();
        assert_eq!(light.angular_diameter(), diameter);
    }
}

#[test]
fn point_and_spot_lights_need_a_positive_range_and_a_non_negative_source() {
    for bad in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        refuses(&PointLight3D::default(), Light3DError::RangeOutOfRange, |light| {
            light.set_range(bad)
        });
        refuses(&SpotLight3D::default(), Light3DError::RangeOutOfRange, |light| {
            light.set_range(bad)
        });
    }
    for bad in [-0.1, f32::INFINITY, f32::NAN] {
        refuses(
            &PointLight3D::default(),
            Light3DError::SourceRadiusOutOfRange,
            |light| light.set_source_radius(bad),
        );
        refuses(&SpotLight3D::default(), Light3DError::SourceRadiusOutOfRange, |light| {
            light.set_source_radius(bad)
        });
    }
    let point = PointLight3D::default()
        .with_range(0.01)
        .and_then(|light| light.with_source_radius(0.25))
        .unwrap();
    assert_eq!((point.range(), point.source_radius()), (0.01, 0.25));
    let spot = SpotLight3D::default()
        .with_range(0.01)
        .and_then(|light| light.with_source_radius(0.25))
        .unwrap();
    assert_eq!((spot.range(), spot.source_radius()), (0.01, 0.25));
}

#[test]
fn a_spot_light_orders_its_cone_angles_within_pi() {
    let start = SpotLight3D::default()
        .with_outer_angle(0.5)
        .and_then(|light| light.with_inner_angle(0.25))
        .unwrap();
    for bad in [-0.1, PI + 0.01, f32::NAN] {
        refuses(&start, Light3DError::SpotAngleOutOfRange, |light| {
            light.set_inner_angle(bad)
        });
        refuses(&start, Light3DError::SpotAngleOutOfRange, |light| {
            light.set_outer_angle(bad)
        });
    }
    refuses(&start, Light3DError::InnerAngleExceedsOuter, |light| {
        light.set_inner_angle(0.6)
    });
    refuses(&start, Light3DError::InnerAngleExceedsOuter, |light| {
        light.set_outer_angle(0.2)
    });

    let mut light = start;
    light.set_inner_angle(0.5).unwrap();
    assert_eq!((light.inner_angle(), light.outer_angle()), (0.5, 0.5));
    light.set_inner_angle(0.0).unwrap();
    light.set_outer_angle(PI).unwrap();
    assert_eq!((light.inner_angle(), light.outer_angle()), (0.0, PI));
    light.set_outer_angle(0.0).unwrap();
    assert_eq!((light.inner_angle(), light.outer_angle()), (0.0, 0.0));
}

#[test]
fn area_lights_need_a_positive_shape() {
    for bad in [Vec2::new(0.0, 1.0), Vec2::new(1.0, f32::NAN), Vec2::INFINITY] {
        refuses(&RectLight::default(), Light3DError::SizeOutOfRange, |light| {
            light.set_size(bad)
        });
    }
    for bad in [0.0, -1.0, f32::INFINITY, f32::NAN] {
        refuses(&DiscLight::default(), Light3DError::RadiusOutOfRange, |light| {
            light.set_radius(bad)
        });
    }
    let rect = RectLight::default().with_size(Vec2::new(0.5, 2.0)).unwrap();
    assert_eq!(rect.size(), Vec2::new(0.5, 2.0));
    let disc = DiscLight::default().with_radius(0.25).unwrap();
    assert_eq!(disc.radius(), 0.25);
}

#[test]
fn a_reflection_probe_needs_a_finite_positive_volume() {
    let start = ReflectionProbe::default();
    refuses(&start, Light3DError::CenterOutOfRange, |probe| {
        probe.set_center(Vec3::new(f32::NAN, 0.0, 0.0))
    });
    for bad in [Vec3::new(1.0, f32::INFINITY, 1.0), Vec3::new(1.0, 1.0, 0.0)] {
        refuses(&start, Light3DError::SizeOutOfRange, |probe| probe.set_size(bad));
    }
    for bad in [f32::NAN, 0.0] {
        refuses(&start, Light3DError::RadiusOutOfRange, |probe| probe.set_radius(bad));
    }
    for bad in [f32::INFINITY, -0.1] {
        refuses(&start, Light3DError::BlendDistanceOutOfRange, |probe| {
            probe.set_blend_distance(bad)
        });
    }
    let probe = start
        .with_center(Vec3::NEG_ONE)
        .and_then(|probe| probe.with_size(Vec3::splat(0.5)))
        .and_then(|probe| probe.with_radius(0.75))
        .and_then(|probe| probe.with_blend_distance(0.0))
        .unwrap();
    assert_eq!(probe.center(), Vec3::NEG_ONE);
    assert_eq!(probe.size(), Vec3::splat(0.5));
    assert_eq!(probe.radius(), 0.75);
    assert_eq!(probe.blend_distance(), 0.0);
}

#[test]
fn a_probe_volume_needs_a_positive_box_and_spacing() {
    let start = ProbeVolume::default();
    for bad in [Vec3::new(0.0, 1.0, 1.0), Vec3::new(1.0, f32::NAN, 1.0)] {
        refuses(&start, Light3DError::SizeOutOfRange, |volume| {
            set_probe_volume_size(volume, bad)
        });
    }
    for bad in [0.0, f32::INFINITY] {
        refuses(&start, Light3DError::SpacingOutOfRange, |volume| {
            set_probe_volume_spacing(volume, bad)
        });
    }
    for bad in [-1.0, f32::NAN] {
        refuses(&start, Light3DError::BlendDistanceOutOfRange, |volume| {
            volume.set_blend_distance(bad)
        });
    }
    let mut volume = start;
    set_probe_volume_size(&mut volume, Vec3::new(4.0, 2.0, 1.0)).unwrap();
    set_probe_volume_spacing(&mut volume, 0.5).unwrap();
    volume.set_blend_distance(0.0).unwrap();
    assert_eq!(volume.size(), Vec3::new(4.0, 2.0, 1.0));
    assert_eq!(volume.spacing(), 0.5);
    assert_eq!(volume.blend_distance(), 0.0);
}
