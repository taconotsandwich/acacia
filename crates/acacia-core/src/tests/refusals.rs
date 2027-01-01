use std::panic::catch_unwind;

use serde::de::DeserializeOwned;

use crate::engine::{aabb3d, color, ray, rect};
use crate::{Aabb3D, Capsule, Circle, Color, OrientedBox, Quaternion, Ray, Ray2D, Rect, Sphere, Vector2, Vector3};

const NOT_FINITE: [f32; 3] = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];

fn refuses<T>(make: impl FnOnce() -> T + core::panic::UnwindSafe) -> bool {
    catch_unwind(make).is_err()
}

fn reads<T: DeserializeOwned>(text: &str) -> bool {
    let table: toml::Table = text.parse().expect("the text is TOML");
    table.try_into::<T>().is_ok()
}

#[test]
fn a_color_holds_channels_from_zero_to_one() {
    assert_eq!(Color::new(0.0, 0.25, 0.5, 1.0).g(), 0.25);
    for channel in [-0.001, 1.001, f32::NAN, f32::INFINITY] {
        for index in 0..4 {
            let mut channels = [0.5; 4];
            channels[index] = channel;
            let [r, g, b, a] = channels;
            assert_eq!(Color::try_new(r, g, b, a), None, "{channels:?}");
            assert!(refuses(move || Color::new(r, g, b, a)), "{channels:?}");
        }
    }
}

#[test]
fn a_color_from_engine_numbers_takes_the_nearest_channels() {
    assert_eq!(color(-1.0, 0.25, 2.0, 1.0), Color::new(0.0, 0.25, 1.0, 1.0));
    assert_eq!(
        color(f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::NAN),
        Color::new(0.0, 1.0, 0.0, 0.0)
    );
}

#[test]
fn round_shapes_refuse_a_radius_that_is_negative_or_not_finite() {
    assert_eq!(Sphere::new(Vector3::ONE, 0.0).radius(), 0.0);
    assert_eq!(Circle::new(Vector2::ONE, 0.0).radius(), 0.0);
    assert_eq!(Capsule::new(Vector3::ONE, Vector3::ONE, 0.0).radius(), 0.0);
    for radius in NOT_FINITE.into_iter().chain([-1.0]) {
        assert!(refuses(move || Sphere::new(Vector3::ZERO, radius)), "{radius}");
        assert!(refuses(move || Circle::new(Vector2::ZERO, radius)), "{radius}");
        assert!(
            refuses(move || Capsule::new(Vector3::ZERO, Vector3::ONE, radius)),
            "{radius}"
        );
    }
    for number in NOT_FINITE {
        let (point, flat) = (Vector3::new(0.0, number, 0.0), Vector2::new(number, 0.0));
        assert!(refuses(move || Sphere::new(point, 1.0)), "{number}");
        assert!(refuses(move || Circle::new(flat, 1.0)), "{number}");
        assert!(refuses(move || Capsule::new(point, Vector3::ONE, 1.0)), "{number}");
        assert!(refuses(move || Capsule::new(Vector3::ONE, point, 1.0)), "{number}");
    }
}

#[test]
fn an_oriented_box_refuses_half_extents_that_are_negative_or_not_finite() {
    let flat = OrientedBox::new(Vector3::ONE, Vector3::ZERO, Quaternion::IDENTITY);
    assert_eq!(flat.half_extents(), Vector3::ZERO);
    for size in NOT_FINITE.into_iter().chain([-1.0]) {
        for half_extents in [
            Vector3::new(size, 1.0, 1.0),
            Vector3::new(1.0, size, 1.0),
            Vector3::new(1.0, 1.0, size),
        ] {
            assert!(
                refuses(move || OrientedBox::new(Vector3::ZERO, half_extents, Quaternion::IDENTITY)),
                "{half_extents}"
            );
        }
    }
    for number in NOT_FINITE {
        let center = Vector3::new(number, 0.0, 0.0);
        let rotation = Quaternion::new(0.0, number, 0.0, 1.0);
        assert!(
            refuses(move || OrientedBox::new(center, Vector3::ONE, Quaternion::IDENTITY)),
            "{number}"
        );
        assert!(
            refuses(move || OrientedBox::new(Vector3::ZERO, Vector3::ONE, rotation)),
            "{number}"
        );
    }
}

#[test]
fn boxes_refuse_numbers_that_are_not_finite_and_take_inverted_corners() {
    for number in NOT_FINITE {
        let (point, flat) = (Vector3::new(0.0, 0.0, number), Vector2::new(0.0, number));
        assert!(refuses(move || Aabb3D::new(point, Vector3::ONE)), "{number}");
        assert!(refuses(move || Aabb3D::from_min_max(Vector3::ZERO, point)), "{number}");
        assert!(
            refuses(move || Aabb3D::from_center_half_extents(point, Vector3::ONE)),
            "{number}"
        );
        assert!(
            refuses(move || Aabb3D::from_center_size(Vector3::ZERO, point)),
            "{number}"
        );
        assert!(refuses(move || Rect::from_min_max(flat, Vector2::ONE)), "{number}");
        assert!(
            refuses(move || Rect::from_center_half_extents(Vector2::ZERO, flat)),
            "{number}"
        );
        for index in 0..4 {
            let mut numbers = [1.0; 4];
            numbers[index] = number;
            let [x, y, width, height] = numbers;
            assert!(refuses(move || Rect::new(x, y, width, height)), "{numbers:?}");
        }
    }
    assert!(Aabb3D::new(Vector3::ONE, Vector3::ZERO).is_empty());
    assert!(Aabb3D::from_center_size(Vector3::ZERO, -Vector3::ONE).is_empty());
    assert!(Rect::from_min_max(Vector2::ONE, Vector2::ZERO).is_empty());
}

#[test]
fn boxes_from_engine_numbers_hold_what_they_are_given() {
    let open = aabb3d(glam::Vec3::NEG_INFINITY, glam::Vec3::INFINITY);
    assert!(open.contains_point(Vector3::splat(1e30)));
    assert_eq!(rect(0.0, 1.0, f32::INFINITY, 2.0).width(), f32::INFINITY);
}

#[test]
fn a_ray_normalizes_its_direction() {
    for length in [1e-30, 0.5, 1.0, 40.0, 1e30] {
        let ray = Ray::new(Vector3::ONE, Vector3::new(0.0, -length, 0.0));
        assert_eq!(ray.direction(), -Vector3::UNIT_Y, "{length}");
        assert_eq!(ray.get_point(2.0), Vector3::new(1.0, -1.0, 1.0), "{length}");
        let ray = Ray2D::new(Vector2::ONE, Vector2::new(length, 0.0));
        assert_eq!(ray.direction(), Vector2::UNIT_X, "{length}");
        assert_eq!(ray.get_point(2.0), Vector2::new(3.0, 1.0), "{length}");
    }
}

#[test]
fn a_ray_without_a_direction_is_refused() {
    assert_eq!(Ray::try_new(Vector3::ZERO, Vector3::ZERO), None);
    assert_eq!(Ray2D::try_new(Vector2::ZERO, Vector2::ZERO), None);
    assert!(refuses(|| Ray::new(Vector3::ZERO, Vector3::ZERO)));
    assert!(refuses(|| Ray2D::new(Vector2::ZERO, Vector2::ZERO)));
    for number in NOT_FINITE {
        let (point, flat) = (Vector3::new(1.0, number, 0.0), Vector2::new(1.0, number));
        assert_eq!(Ray::try_new(point, Vector3::ONE), None, "{number}");
        assert_eq!(Ray::try_new(Vector3::ONE, point), None, "{number}");
        assert_eq!(Ray2D::try_new(flat, Vector2::ONE), None, "{number}");
        assert_eq!(Ray2D::try_new(Vector2::ONE, flat), None, "{number}");
    }
}

#[test]
fn an_engine_ray_keeps_its_numbers() {
    let direction = glam::Vec3::new(0.6, 0.0, 0.8);
    let made = ray(glam::Vec3::X, direction);
    assert_eq!(made.origin(), Vector3::UNIT_X);
    assert_eq!(made.direction(), Vector3::new(0.6, 0.0, 0.8));
    assert!(ray(glam::Vec3::NAN, direction).origin().x.is_nan());
}

#[test]
fn stored_values_pass_the_same_checks() {
    assert!(reads::<Color>("r = 0.0\ng = 1.0\nb = 0.5\na = 1.0"));
    assert!(!reads::<Color>("r = 1.5\ng = 1.0\nb = 0.5\na = 1.0"));
    assert!(reads::<Rect>("x = 0.0\ny = 0.0\nwidth = -1.0\nheight = 1.0"));
    assert!(!reads::<Rect>("x = 0.0\ny = 0.0\nwidth = nan\nheight = 1.0"));
    assert!(reads::<Aabb3D>("min = [1.0, 0.0, 0.0]\nmax = [0.0, 0.0, 0.0]"));
    assert!(reads::<Aabb3D>("min = [inf, inf, inf]\nmax = [-inf, -inf, -inf]"));
    assert!(!reads::<Aabb3D>("min = [0.0, 0.0, 0.0]\nmax = [inf, 0.0, 0.0]"));
    assert!(reads::<Sphere>("center = [0.0, 0.0, 0.0]\nradius = 1.0"));
    assert!(!reads::<Sphere>("center = [0.0, 0.0, 0.0]\nradius = -1.0"));
    assert!(!reads::<Circle>("center = [0.0, 0.0]\nradius = -1.0"));
    assert!(!reads::<Capsule>(
        "start = [0.0, 0.0, 0.0]\nend = [0.0, 1.0, 0.0]\nradius = inf"
    ));
    assert!(!reads::<OrientedBox>(
        "center = [0.0, 0.0, 0.0]\nhalf_extents = [-1.0, 1.0, 1.0]\nrotation = [0.0, 0.0, 0.0, 1.0]"
    ));
    assert!(reads::<Ray>("origin = [0.0, 0.0, 0.0]\ndirection = [0.0, 2.0, 0.0]"));
    assert!(!reads::<Ray>("origin = [0.0, 0.0, 0.0]\ndirection = [0.0, 0.0, 0.0]"));
    assert!(!reads::<Ray2D>("origin = [0.0, 0.0]\ndirection = [0.0, 0.0]"));
}
