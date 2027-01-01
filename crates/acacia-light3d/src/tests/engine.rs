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
        for bad in [999.9, 20_000.1, -100.0, f32::NAN, f32::INFINITY] {
            refuses(&start, Light3DError::ColorTemperatureOutOfRange, |light| {
                light.set_color_temperature(bad)
            });
        }
        for bad in [
            ShadowBias {
                depth: -0.001,
                ..Default::default()
            },
            ShadowBias {
                slope: -0.1,
                ..Default::default()
            },
            ShadowBias {
                normal: -0.01,
                ..Default::default()
            },
            ShadowBias {
                depth: f32::NAN,
                ..Default::default()
            },
            ShadowBias {
                slope: f32::INFINITY,
                ..Default::default()
            },
            ShadowBias {
                normal: f32::NEG_INFINITY,
                ..Default::default()
            },
        ] {
            refuses(&start, Light3DError::ShadowBiasOutOfRange, |light| {
                light.set_shadow_bias(Some(bad))
            });
        }

        let zero_bias = ShadowBias {
            depth: 0.0,
            slope: 0.0,
            normal: 0.0,
            ..Default::default()
        };
        let mut light = start;
        light.set_color(Color::new(1.0, 0.5, 0.0, 7.0)).unwrap();
        light.set_intensity(0.0).unwrap();
        light.set_shadow_resolution(1).unwrap();
        light.set_use_color_temperature(true);
        light.set_color_temperature(1_000.0).unwrap();
        light.set_color_temperature(20_000.0).unwrap();
        light.set_shadow_bias(Some(zero_bias)).unwrap();
        assert_eq!(light.color(), Color::new(1.0, 0.5, 0.0, 1.0));
        assert_eq!(light.intensity(), 0.0);
        assert_eq!(light.shadow_resolution(), 1);
        assert!(light.use_color_temperature());
        assert_eq!(light.color_temperature(), 20_000.0);
        assert_eq!(light.shadow_bias(), Some(zero_bias));
        let built = <$light>::default()
            .with_color(Color::new(1.0, 0.5, 0.0, 1.0))
            .and_then(|light| light.with_intensity(0.0))
            .and_then(|light| light.with_shadow_resolution(1))
            .map(|light| light.with_use_color_temperature(true))
            .and_then(|light| light.with_color_temperature(20_000.0))
            .and_then(|light| light.with_shadow_bias(Some(zero_bias)));
        assert_eq!(built, Ok(light));
    }};
}

macro_rules! assert_volumetric_light_rules {
    ($light:ty) => {{
        let start = <$light>::default();
        for bad in [-0.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            refuses(&start, Light3DError::VolumetricIntensityOutOfRange, |light| {
                light.set_volumetric_intensity(bad)
            });
        }
        let mut light = start;
        light.set_volumetric_intensity(0.0).unwrap();
        assert_eq!(light.volumetric_intensity(), 0.0);
        assert_eq!(<$light>::default().with_volumetric_intensity(0.0), Ok(light));
    }};
}

#[test]
fn every_light_refuses_a_bad_color_intensity_or_shadow_resolution() {
    assert_shared_light_rules!(DirectionalLight3D);
    assert_shared_light_rules!(PointLight3D);
    assert_shared_light_rules!(SpotLight3D);
    assert_shared_light_rules!(RectLight);
    assert_shared_light_rules!(DiscLight);
    assert_volumetric_light_rules!(DirectionalLight3D);
    assert_volumetric_light_rules!(PointLight3D);
    assert_volumetric_light_rules!(SpotLight3D);
}

#[test]
fn a_directional_light_is_at_most_half_a_turn_wide() {
    let start = DirectionalLight3D::default();
    for bad in [-0.1, PI + 0.01, f32::NAN, f32::INFINITY] {
        refuses(&start, Light3DError::AngularDiameterOutOfRange, |light| {
            light.set_angular_diameter(bad)
        });
    }
    for diameter in [0.0, PI] {
        let light = start.clone().with_angular_diameter(diameter).unwrap();
        assert_eq!(light.angular_diameter(), diameter);
    }
}

#[test]
fn directional_cookie_size_must_be_finite_and_positive() {
    let start = DirectionalLight3D::default();
    assert_eq!(start.cookie_size(), Vec2::splat(10.0));
    for bad in [
        Vec2::new(0.0, 10.0),
        Vec2::new(10.0, 0.0),
        Vec2::new(-1.0, 5.0),
        Vec2::new(f32::NAN, 5.0),
        Vec2::new(5.0, f32::INFINITY),
    ] {
        refuses(&start, Light3DError::CookieSizeOutOfRange, |light| {
            light.set_cookie_size(bad)
        });
    }
    let light = start.with_cookie_size(Vec2::new(4.0, 8.0)).unwrap();
    assert_eq!(light.cookie_size(), Vec2::new(4.0, 8.0));
}

#[test]
fn cookie_and_ies_profile_round_trip_in_components_and_serde() {
    use acacia_core::AssetId;
    use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};

    let cookie_id = AssetId::from_uuid(uuid::Uuid::from_u128(0x1111_2222_3333_4444_5555_6666_7777_8888));
    let render_asset_id = AssetId::from_uuid(uuid::Uuid::from_u128(0x2222_3333_4444_5555_6666_7777_8888_9999));
    let ies_id = AssetId::from_uuid(uuid::Uuid::from_u128(0xAAAA_BBBB_CCCC_DDDD_EEEE_FFFF_0000_1111));
    let asset_cookie = texture_ref_from_parts(TextureRefParts::Texture(cookie_id));
    let render_asset_cookie = texture_ref_from_parts(TextureRefParts::RenderTexture(render_asset_id));
    let ies = texture_ref_from_parts(TextureRefParts::Texture(ies_id));
    let runtime = texture_ref_from_parts(TextureRefParts::RuntimeTexture(42));
    let render_tex = texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(99));

    // All 5 TextureRefParts kinds round-trip or omit cleanly on cookie fields.
    for (input, expected, expected_present) in [
        (TextureRef::nil(), TextureRef::nil(), false),
        (asset_cookie, asset_cookie, true),
        (render_asset_cookie, render_asset_cookie, true),
        (runtime, TextureRef::nil(), false),
        (render_tex, TextureRef::nil(), false),
    ] {
        let dir = DirectionalLight3D::default()
            .with_cookie(input)
            .with_cookie_size(Vec2::new(2.0, 3.0))
            .unwrap();
        assert_eq!(dir.cookie(), input);
        let encoded = acacia_binary::to_value(&dir).unwrap();
        assert_eq!(
            encoded.as_table().unwrap().get("cookie").is_some(),
            expected_present,
            "cookie presence for {input:?}"
        );
        let decoded: DirectionalLight3D = acacia_binary::from_value(encoded).unwrap();
        assert_eq!(decoded.cookie(), expected, "cookie round-trip for {input:?}");
        assert_eq!(decoded.cookie_size(), Vec2::new(2.0, 3.0));
    }

    // All 5 TextureRefParts kinds on ies_profile (only Asset persists; others omit).
    for (input, expected, expected_present) in [
        (TextureRef::nil(), TextureRef::nil(), false),
        (ies, ies, true),
        (render_asset_cookie, TextureRef::nil(), false),
        (runtime, TextureRef::nil(), false),
        (render_tex, TextureRef::nil(), false),
    ] {
        let point = PointLight3D::default().with_ies_profile(input);
        let encoded = acacia_binary::to_value(&point).unwrap();
        assert_eq!(
            encoded.as_table().unwrap().get("ies_profile").is_some(),
            expected_present,
            "ies_profile presence for {input:?}"
        );
        let decoded: PointLight3D = acacia_binary::from_value(encoded).unwrap();
        assert_eq!(decoded.ies_profile(), expected, "ies_profile round-trip for {input:?}");
    }

    // RenderAsset cookies survive save/load on PointLight3D, SpotLight3D, and RectLight.
    let point = PointLight3D::default()
        .with_cookie(render_asset_cookie)
        .with_ies_profile(ies);
    let point_rt: PointLight3D = acacia_binary::from_value(acacia_binary::to_value(&point).unwrap()).unwrap();
    assert_eq!(point_rt.cookie(), render_asset_cookie);
    assert_eq!(point_rt.ies_profile(), ies);

    let spot = SpotLight3D::default()
        .with_cookie(render_asset_cookie)
        .with_ies_profile(ies);
    let spot_rt: SpotLight3D = acacia_binary::from_value(acacia_binary::to_value(&spot).unwrap()).unwrap();
    assert_eq!(spot_rt.cookie(), render_asset_cookie);
    assert_eq!(spot_rt.ies_profile(), ies);

    let rect = RectLight::default().with_cookie(render_asset_cookie);
    let rect_rt: RectLight = acacia_binary::from_value(acacia_binary::to_value(&rect).unwrap()).unwrap();
    assert_eq!(rect_rt.cookie(), render_asset_cookie);
}

#[test]
fn color_temperature_follows_planckian_warm_to_cool_ordering() {
    let warm = color_temperature_to_linear_rgb(2_000.0);
    let neutral = color_temperature_to_linear_rgb(6_500.0);
    let cool = color_temperature_to_linear_rgb(15_000.0);

    for rgb in [warm, neutral, cool] {
        assert!(rgb.is_finite() && rgb.min_element() >= 0.0 && (rgb.max_element() - 1.0).abs() < 1e-5);
    }
    assert!(warm.x > warm.y && warm.y > warm.z, "2000 K must be warm: {warm:?}");
    assert!(
        (neutral.x - neutral.z).abs() < 0.05 && neutral.y > 0.9,
        "6500 K must be near-neutral: {neutral:?}"
    );
    assert!(cool.z > cool.y && cool.y > cool.x, "15000 K must be cool: {cool:?}");

    // Out-of-range values clamp cleanly and non-finite falls back to 6500 K.
    assert_eq!(
        color_temperature_to_linear_rgb(500.0),
        color_temperature_to_linear_rgb(1_000.0)
    );
    assert_eq!(
        color_temperature_to_linear_rgb(50_000.0),
        color_temperature_to_linear_rgb(20_000.0)
    );
    assert_eq!(color_temperature_to_linear_rgb(f32::NAN), neutral);
    assert_eq!(color_temperature_to_linear_rgb(f32::INFINITY), neutral);

    // linear_light_color leaves color unchanged when use_color_temperature is false.
    let tint = Color::new(0.8, 0.5, 0.25, 1.0);
    let base = tint.to_linear().truncate();
    assert_eq!(linear_light_color(tint, false, 2_000.0), base);
    assert_eq!(linear_light_color(tint, true, 2_000.0), base * warm);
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
