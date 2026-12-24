use super::*;

type Error = Light2DWriteError;

#[test]
fn point_replacement_keeps_valid_values_and_names_each_bad_field() {
    let current = PointLight2D::default();
    let next = PointLight2D::default()
        .with_color(Vec3::new(1.0, 0.0, 0.5))
        .with_intensity(0.0)
        .with_radius(0.01)
        .with_falloff(0.5);
    assert_eq!(check_replace_point_light_2d(&current, next.clone()), Ok(next.clone()));
    let mut target = current.clone();
    apply_replace_point_light_2d(&mut target, next.clone());
    assert_eq!(target, next);
    for (bad, error) in [
        (
            next.clone().with_color(Vec3::new(1.1, 0.0, 0.0)),
            Error::ColorChannelOutOfRange("2D light color red"),
        ),
        (
            next.clone().with_color(Vec3::new(0.0, f32::NAN, 0.0)),
            Error::ColorChannelOutOfRange("2D light color green"),
        ),
        (
            next.clone().with_color(Vec3::new(0.0, 0.0, -0.1)),
            Error::ColorChannelOutOfRange("2D light color blue"),
        ),
        (
            next.clone().with_intensity(-0.1),
            Error::NegativeOrNonFinite("2D light intensity"),
        ),
        (
            next.clone().with_radius(0.0),
            Error::NonPositiveOrNonFinite("2D point light radius"),
        ),
        (
            next.clone().with_falloff(f32::INFINITY),
            Error::NonPositiveOrNonFinite("2D point light falloff"),
        ),
    ] {
        assert_eq!(check_replace_point_light_2d(&current, bad), Err(error));
    }
}

#[test]
fn directional_replacement_needs_a_finite_non_zero_direction() {
    let current = DirectionalLight2D::default();
    let next = DirectionalLight2D::default()
        .with_intensity(2.0)
        .with_direction(Vec2::new(1.0e-3, 0.0));
    assert_eq!(
        check_replace_directional_light_2d(&current, next.clone()),
        Ok(next.clone())
    );
    let mut target = current.clone();
    apply_replace_directional_light_2d(&mut target, next.clone());
    assert_eq!(target, next);
    for (bad, error) in [
        (next.clone().with_direction(Vec2::ZERO), Error::ZeroDirection),
        (
            next.clone().with_direction(Vec2::new(f32::MAX, f32::MAX)),
            Error::ZeroDirection,
        ),
        (
            next.clone().with_direction(Vec2::new(f32::NAN, 1.0)),
            Error::NonFiniteDirection,
        ),
        (
            next.clone().with_direction(Vec2::new(1.0, f32::INFINITY)),
            Error::NonFiniteDirection,
        ),
        (
            next.clone().with_intensity(f32::NAN),
            Error::NegativeOrNonFinite("2D light intensity"),
        ),
        (
            next.clone().with_color(Vec3::new(2.0, 0.0, 0.0)),
            Error::ColorChannelOutOfRange("2D light color red"),
        ),
    ] {
        assert_eq!(check_replace_directional_light_2d(&current, bad), Err(error));
    }
}

#[test]
fn ambient_replacement_checks_colour_and_intensity() {
    let current = AmbientLight::default();
    let next = AmbientLight::default()
        .with_color(Vec3::new(0.1, 0.2, 0.3))
        .with_intensity(0.0);
    assert_eq!(check_replace_ambient_light(&current, next.clone()), Ok(next.clone()));
    let mut target = current.clone();
    apply_replace_ambient_light(&mut target, next.clone());
    assert_eq!(target, next);
    assert_eq!(
        check_replace_ambient_light(&current, next.clone().with_intensity(-1.0)),
        Err(Error::NegativeOrNonFinite("2D light intensity"))
    );
    assert_eq!(
        check_replace_ambient_light(&current, next.with_color(Vec3::new(0.0, 0.0, 1.5))),
        Err(Error::ColorChannelOutOfRange("2D light color blue"))
    );
}
