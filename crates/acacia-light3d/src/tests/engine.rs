use super::*;
use crate::components::AtmosphereLight;
use crate::probe_volume::ProbeVolumeMode;
use glam::Vec2;

type Error = Light3DWriteError;

#[test]
fn directional_replacement_keeps_valid_values_and_names_each_bad_field() {
    let current = DirectionalLight3D::default();
    let next = DirectionalLight3D::default()
        .with_atmosphere_light(AtmosphereLight::Primary)
        .with_color(Vec3::new(1.0, 0.5, 0.0))
        .with_intensity(0.0)
        .with_angular_diameter(180.0)
        .with_shadow_resolution(1);
    assert_eq!(
        check_replace_directional_light_3d(&current, next.clone()),
        Ok(next.clone())
    );
    let mut target = current.clone();
    apply_replace_directional_light_3d(&mut target, next.clone());
    assert_eq!(target, next);
    for (bad, error) in [
        (
            next.clone().with_color(Vec3::new(1.1, 0.0, 0.0)),
            Error::ColorChannelOutOfRange("light color red"),
        ),
        (
            next.clone().with_color(Vec3::new(0.0, -0.1, 0.0)),
            Error::ColorChannelOutOfRange("light color green"),
        ),
        (
            next.clone().with_color(Vec3::new(0.0, 0.0, f32::NAN)),
            Error::ColorChannelOutOfRange("light color blue"),
        ),
        (
            next.clone().with_intensity(-0.1),
            Error::NegativeOrNonFinite("light intensity"),
        ),
        (next.clone().with_shadow_resolution(0), Error::ZeroShadowResolution),
        (
            next.clone().with_angular_diameter(-0.1),
            Error::NegativeOrNonFinite("light angular diameter"),
        ),
        (
            next.clone().with_angular_diameter(180.1),
            Error::AngularDiameterTooLarge,
        ),
    ] {
        assert_eq!(check_replace_directional_light_3d(&current, bad), Err(error));
    }
}

#[test]
fn point_replacement_needs_a_positive_range_and_a_non_negative_source() {
    let current = PointLight3D::default();
    let next = PointLight3D::default()
        .with_range(0.01)
        .with_source_radius(0.0)
        .with_intensity(5.0);
    assert_eq!(check_replace_point_light_3d(&current, next.clone()), Ok(next.clone()));
    let mut target = current.clone();
    apply_replace_point_light_3d(&mut target, next.clone());
    assert_eq!(target, next);
    for (bad, error) in [
        (
            next.clone().with_range(0.0),
            Error::NonPositiveOrNonFinite("light range"),
        ),
        (
            next.clone().with_range(f32::INFINITY),
            Error::NonPositiveOrNonFinite("light range"),
        ),
        (
            next.clone().with_source_radius(-0.1),
            Error::NegativeOrNonFinite("light source radius"),
        ),
        (
            next.clone().with_intensity(f32::NAN),
            Error::NegativeOrNonFinite("light intensity"),
        ),
        (next.clone().with_shadow_resolution(0), Error::ZeroShadowResolution),
        (
            next.clone().with_color(Vec3::new(2.0, 0.0, 0.0)),
            Error::ColorChannelOutOfRange("light color red"),
        ),
    ] {
        assert_eq!(check_replace_point_light_3d(&current, bad), Err(error));
    }
}

#[test]
fn spot_replacement_orders_its_cone_angles_within_pi() {
    let current = SpotLight::default();
    let next = SpotLight::default()
        .with_inner_angle(0.5)
        .with_outer_angle(0.5)
        .with_range(3.0);
    assert_eq!(check_replace_spot_light(&current, next.clone()), Ok(next.clone()));
    let widest = next
        .clone()
        .with_inner_angle(0.0)
        .with_outer_angle(std::f32::consts::PI);
    assert_eq!(check_replace_spot_light(&current, widest.clone()), Ok(widest));
    let mut target = current.clone();
    apply_replace_spot_light(&mut target, next.clone());
    assert_eq!(target, next);
    for (bad, error) in [
        (next.clone().with_inner_angle(0.6), Error::InnerAngleExceedsOuter),
        (
            next.clone().with_inner_angle(-0.1),
            Error::SpotAngleOutOfRange("spot light inner angle"),
        ),
        (
            next.clone().with_outer_angle(std::f32::consts::PI + 0.01),
            Error::SpotAngleOutOfRange("spot light outer angle"),
        ),
        (
            next.clone().with_range(-1.0),
            Error::NonPositiveOrNonFinite("light range"),
        ),
        (
            next.clone().with_source_radius(f32::NAN),
            Error::NegativeOrNonFinite("light source radius"),
        ),
        (
            next.clone().with_intensity(-1.0),
            Error::NegativeOrNonFinite("light intensity"),
        ),
        (next.clone().with_shadow_resolution(0), Error::ZeroShadowResolution),
        (
            next.clone().with_color(Vec3::new(0.0, 1.5, 0.0)),
            Error::ColorChannelOutOfRange("light color green"),
        ),
    ] {
        assert_eq!(check_replace_spot_light(&current, bad), Err(error));
    }
}

#[test]
fn area_replacements_need_a_positive_shape() {
    let rect = RectLight::default().with_size(Vec2::new(0.5, 2.0));
    assert_eq!(
        check_replace_rect_light(&RectLight::default(), rect.clone()),
        Ok(rect.clone())
    );
    let mut target = RectLight::default();
    apply_replace_rect_light(&mut target, rect.clone());
    assert_eq!(target, rect);
    for (bad, error) in [
        (
            rect.clone().with_size(Vec2::new(0.0, 1.0)),
            Error::NonPositiveOrNonFinite("rect light width"),
        ),
        (
            rect.clone().with_size(Vec2::new(1.0, f32::NAN)),
            Error::NonPositiveOrNonFinite("rect light height"),
        ),
        (
            rect.clone().with_intensity(-1.0),
            Error::NegativeOrNonFinite("light intensity"),
        ),
        (rect.clone().with_shadow_resolution(0), Error::ZeroShadowResolution),
        (
            rect.clone().with_color(Vec3::new(0.0, 0.0, 1.5)),
            Error::ColorChannelOutOfRange("light color blue"),
        ),
    ] {
        assert_eq!(check_replace_rect_light(&RectLight::default(), bad), Err(error));
    }

    let disc = DiscLight::default().with_radius(0.25);
    assert_eq!(
        check_replace_disc_light(&DiscLight::default(), disc.clone()),
        Ok(disc.clone())
    );
    let mut target = DiscLight::default();
    apply_replace_disc_light(&mut target, disc.clone());
    assert_eq!(target, disc);
    for (bad, error) in [
        (
            disc.clone().with_radius(0.0),
            Error::NonPositiveOrNonFinite("disc light radius"),
        ),
        (
            disc.clone().with_intensity(f32::NAN),
            Error::NegativeOrNonFinite("light intensity"),
        ),
        (disc.clone().with_shadow_resolution(0), Error::ZeroShadowResolution),
        (
            disc.clone().with_color(Vec3::new(-1.0, 0.0, 0.0)),
            Error::ColorChannelOutOfRange("light color red"),
        ),
    ] {
        assert_eq!(check_replace_disc_light(&DiscLight::default(), bad), Err(error));
    }
}

#[test]
fn reflection_probe_replacement_needs_a_finite_positive_volume() {
    let current = ReflectionProbe::default();
    let next = ReflectionProbe::default()
        .with_size(Vec3::splat(0.5))
        .with_radius(0.5)
        .with_blend_distance(0.0)
        .with_culling_mask(3);
    assert_eq!(check_replace_reflection_probe(&current, next.clone()), Ok(next.clone()));
    let mut target = current.clone();
    apply_replace_reflection_probe(&mut target, next.clone());
    assert_eq!(target, next);
    for bad in [
        next.clone().with_center(Vec3::new(f32::NAN, 0.0, 0.0)),
        next.clone().with_size(Vec3::new(1.0, f32::INFINITY, 1.0)),
        next.clone().with_size(Vec3::new(1.0, 1.0, 0.0)),
        next.clone().with_radius(f32::NAN),
        next.clone().with_radius(0.0),
        next.clone().with_blend_distance(f32::INFINITY),
        next.clone().with_blend_distance(-0.1),
    ] {
        assert_eq!(
            check_replace_reflection_probe(&current, bad),
            Err(Error::InvalidReflectionProbe)
        );
    }
}

#[test]
fn probe_volume_replacement_follows_the_volume_rule() {
    let current = ProbeVolume::default();
    let next = ProbeVolume::default()
        .with_mode(ProbeVolumeMode::Baked)
        .with_size(Vec3::new(4.0, 2.0, 1.0))
        .with_spacing(0.5)
        .with_priority(3);
    assert_eq!(check_replace_probe_volume(&current, next.clone()), Ok(next.clone()));
    let mut target = current.clone();
    apply_replace_probe_volume(&mut target, next.clone());
    assert_eq!(target, next);
    for bad in [
        next.clone().with_size(Vec3::new(0.0, 1.0, 1.0)),
        next.clone().with_spacing(0.0),
        next.clone().with_blend_distance(-1.0),
    ] {
        assert_eq!(
            check_replace_probe_volume(&current, bad),
            Err(Error::InvalidProbeVolume)
        );
    }
}
