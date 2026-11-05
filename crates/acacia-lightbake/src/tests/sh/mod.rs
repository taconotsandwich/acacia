use std::f32::consts::PI;

use glam::Vec3;

use super::*;

/// The projection of a uniform radiance over the whole sphere.
fn uniform(radiance: Vec3) -> ShL1 {
    let mut sh = ShL1::default();
    sh.coefficients[0] = radiance * (4.0 * PI * Y0);
    sh
}

#[test]
fn uniform_radiance_gives_pi_times_radiance_in_every_direction() {
    let sh = uniform(Vec3::new(1.0, 2.0, 3.0));
    for normal in [Vec3::X, Vec3::NEG_Y, Vec3::new(1.0, 1.0, -1.0).normalize()] {
        assert!(
            sh.irradiance(normal)
                .abs_diff_eq(Vec3::new(PI, 2.0 * PI, 3.0 * PI), 1e-5)
        );
        assert!(
            sh.radiance(normal)
                .abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-5)
        );
    }
}

#[test]
fn band_one_follows_the_sample_direction() {
    let mut sh = ShL1::default();
    sh.add_sample(Vec3::Z, Vec3::ONE, 1.0);

    // Y0^2 + Y1^2 = 1/pi towards the sample, Y0^2 - Y1^2 = -1/(2 pi) away.
    assert!(
        sh.radiance(Vec3::Z)
            .abs_diff_eq(Vec3::splat(1.0 / PI), 1e-6)
    );
    assert!(
        sh.radiance(Vec3::NEG_Z)
            .abs_diff_eq(Vec3::splat(-0.5 / PI), 1e-6)
    );
    // pi Y0^2 + (2 pi / 3) Y1^2 = 1/4 + 1/2.
    assert!(sh.irradiance(Vec3::Z).abs_diff_eq(Vec3::splat(0.75), 1e-6));
    // Each band-one coefficient answers to its own axis.
    let mut x = ShL1::default();
    x.add_sample(Vec3::X, Vec3::ONE, 1.0);
    assert!(x.radiance(Vec3::X).abs_diff_eq(sh.radiance(Vec3::Z), 1e-6));
    assert!(x.radiance(Vec3::Y).abs_diff_eq(Vec3::splat(Y0 * Y0), 1e-6));
}
