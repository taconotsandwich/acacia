use std::f32::consts::PI;

use glam::Vec3;

use super::*;
use crate::rng::Pcg32;

/// The Monte Carlo estimate of the irradiance `light` gives `point`, before
/// visibility.
fn estimate(light: &BakeLight, point: Vec3, normal: Vec3, samples: u32) -> Vec3 {
    let mut rng = Pcg32::new(1, 0);
    let total: Vec3 = (0..samples)
        .filter_map(|_| light.sample(point, normal, rng.next_pair()))
        .map(|sample| sample.irradiance)
        .sum();
    total / samples as f32
}

fn relative_error(estimate: f32, expected: f32) -> f32 {
    (estimate - expected).abs() / expected
}

#[test]
fn distance_attenuation_matches_the_renderer() {
    // shaders/pbr/shading/punctual.wgsl: saturate(1 - (d/r)^4)^2 / max(d^2, 1e-6).
    assert_eq!(distance_attenuation(3.0, 0.0), 1.0);
    let expected = (1.0 - 0.5f32.powi(4)).powi(2) / 4.0;
    assert!((distance_attenuation(2.0, 4.0) - expected).abs() < 1e-7);
    assert_eq!(distance_attenuation(4.0, 4.0), 0.0);
    assert_eq!(distance_attenuation(9.0, 4.0), 0.0);
    assert_eq!(spot_attenuation(0.95, 0.9, 0.8), 1.0);
    assert!((spot_attenuation(0.85, 0.9, 0.8) - 0.5).abs() < 1e-5);
    assert_eq!(spot_attenuation(0.7, 0.9, 0.8), 0.0);
}

#[test]
fn point_and_spot_lights_shine_with_the_renderers_falloff() {
    let point = BakeLight::Point {
        position: Vec3::new(0.0, 2.0, 0.0),
        color: Vec3::new(1.0, 0.5, 0.25),
        intensity: 100.0,
        range: 10.0,
        radius: 0.1,
    };
    let normal = Vec3::new(0.6, 0.8, 0.0);
    let sample = point.sample(Vec3::ZERO, normal, [0.3, 0.7]).unwrap();
    let expected = 100.0 * distance_attenuation(2.0, 10.0) * 0.8;
    assert!(
        sample
            .irradiance
            .abs_diff_eq(Vec3::new(1.0, 0.5, 0.25) * expected, 1e-4)
    );
    // A source radius only moves the shadow ray's target over the source.
    assert!((sample.distance - 2.0).abs() < 0.1 + 1e-4);
    assert!(sample.direction.dot(Vec3::Y) > 0.99);
    assert!(point.sample(Vec3::ZERO, Vec3::NEG_Y, [0.3, 0.7]).is_none());

    let spot = |position: Vec3| BakeLight::Spot {
        position,
        direction: Vec3::NEG_Y,
        color: Vec3::ONE,
        intensity: 100.0,
        range: 0.0,
        cos_inner: 0.95,
        cos_outer: 0.9,
        radius: 0.0,
    };
    let below = spot(Vec3::new(0.0, 2.0, 0.0))
        .sample(Vec3::ZERO, Vec3::Y, [0.5, 0.5])
        .unwrap();
    assert!(below.irradiance.abs_diff_eq(Vec3::splat(100.0), 1e-4));
    assert!(
        spot(Vec3::new(2.0, 2.0, 0.0))
            .sample(Vec3::ZERO, Vec3::Y, [0.5, 0.5])
            .is_none()
    );
}

#[test]
fn a_directional_light_gives_its_illuminance_times_the_cosine() {
    let sun = BakeLight::Directional {
        direction: Vec3::new(0.0, -1.0, 0.0),
        color: Vec3::ONE,
        illuminance: 1000.0,
        angular_diameter: 0.0,
    };
    let tilted = Vec3::new(0.8, 0.6, 0.0);
    let sample = sun.sample(Vec3::ZERO, tilted, [0.2, 0.9]).unwrap();
    assert!(sample.irradiance.abs_diff_eq(Vec3::splat(600.0), 1e-3));
    assert_eq!(sample.distance, f32::INFINITY);
    assert!(sun.sample(Vec3::ZERO, Vec3::NEG_Y, [0.2, 0.9]).is_none());

    let wide = BakeLight::Directional {
        direction: Vec3::NEG_Y,
        color: Vec3::ONE,
        illuminance: 1000.0,
        angular_diameter: 0.2,
    };
    let mut rng = Pcg32::new(3, 0);
    for _ in 0..1000 {
        let direction = wide
            .sample(Vec3::ZERO, Vec3::Y, rng.next_pair())
            .unwrap()
            .direction;
        assert!(direction.dot(Vec3::Y) >= 0.1f32.cos() - 1e-6);
    }
}

#[test]
fn a_disc_light_converges_to_its_analytic_irradiance() {
    // On the axis of a facing disc of radius R at height h:
    // E = pi L R^2 / (h^2 + R^2).
    let disc = BakeLight::Disc {
        center: Vec3::new(0.0, 2.0, 0.0),
        normal: Vec3::NEG_Y,
        radius: 1.5,
        color: Vec3::ONE,
        luminance: 10.0,
    };
    let expected = PI * 10.0 * 2.25 / (4.0 + 2.25);

    let estimate = estimate(&disc, Vec3::ZERO, Vec3::Y, 200_000);

    assert!(
        relative_error(estimate.x, expected) < 0.01,
        "{estimate} against {expected}"
    );
    // One-sided: nothing behind the disc.
    assert!(
        disc.sample(Vec3::new(0.0, 3.0, 0.0), Vec3::NEG_Y, [0.5, 0.5])
            .is_none()
    );
}

#[test]
fn a_rect_light_converges_to_its_analytic_irradiance() {
    // Under the centre of a facing square of half-size s at height h, with
    // X = s/h and a = X / sqrt(1 + X^2): E = 4 L a atan(a).
    let rect = BakeLight::Rect {
        center: Vec3::new(0.0, 1.0, 0.0),
        half_u: Vec3::new(0.5, 0.0, 0.0),
        half_v: Vec3::new(0.0, 0.0, 0.5),
        color: Vec3::ONE,
        luminance: 20.0,
    };
    let a = 0.5 / (1.0f32 + 0.25).sqrt();
    let expected = 4.0 * 20.0 * a * a.atan();

    let estimate = estimate(&rect, Vec3::ZERO, Vec3::Y, 200_000);

    assert!(
        relative_error(estimate.x, expected) < 0.01,
        "{estimate} against {expected}"
    );
    // Emits along half_u x half_v (here -Y) only.
    assert!(
        rect.sample(Vec3::new(0.0, 2.0, 0.0), Vec3::NEG_Y, [0.5, 0.5])
            .is_none()
    );
}
