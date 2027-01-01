use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use glam::Vec3;

use crate::AtmosphereMedium;

/// Optical depth straight up from the ground to the top, in closed form: the
/// exponential layers integrate to `scale_height * (1 - exp(-thickness /
/// scale_height))` and the ozone tent, wholly inside the atmosphere, to half
/// its width.
fn zenith_optical_depth(medium: &AtmosphereMedium) -> Vec3 {
    let thickness = medium.thickness();
    let layer = |scale_height: f32| scale_height * (1.0 - (-thickness / scale_height).exp());
    (medium.rayleigh_scattering * layer(medium.rayleigh_scale_height)
        + (medium.mie_scattering + medium.mie_absorption) * layer(medium.mie_scale_height)
        + medium.ozone_absorption * (0.5 * medium.ozone_width))
        .to_glam()
}

#[test]
fn zenith_transmittance_matches_the_closed_form() {
    let earth = AtmosphereMedium::EARTH;
    let expected = (-zenith_optical_depth(&earth)).exp();

    let transmittance = earth.transmittance_to_top(earth.bottom_radius, 1.0);

    assert!(
        (transmittance.to_glam() - expected).abs().max_element() < 1e-4,
        "{transmittance} against {expected}"
    );
}

#[test]
fn the_clear_sky_transmits_red_more_than_blue() {
    let earth = AtmosphereMedium::EARTH;
    let zenith = earth.transmittance_to_top(earth.bottom_radius, 1.0);

    assert!(zenith.x > zenith.y && zenith.y > zenith.z, "{zenith}");
    assert!(zenith.z > 0.7 && zenith.x < 0.95, "{zenith}");
}

#[test]
fn transmittance_falls_towards_the_horizon() {
    let earth = AtmosphereMedium::EARTH;
    let mut previous = Vec3::ONE;
    for step in 0..=20 {
        let mu = 1.0 - step as f32 / 20.0;
        let transmittance = earth.transmittance_to_top(earth.bottom_radius, mu);
        assert!(
            transmittance.to_glam().cmplt(previous).all() && transmittance.to_glam().cmpgt(Vec3::ZERO).all(),
            "mu = {mu}: {transmittance} after {previous}"
        );
        previous = transmittance.to_glam();
    }
}

#[test]
fn rays_that_meet_the_ground_carry_no_sunlight() {
    let earth = AtmosphereMedium::EARTH;
    let r = earth.bottom_radius + 1.0;

    assert!(earth.ray_hits_ground(r, -0.5));
    assert_eq!(earth.transmittance_to_top(r, -0.5), Vector3::ZERO);

    // From 1 km up, the horizon dips by acos(R / (R + 1)), about 1 degree, so
    // a ray just below the level still clears the ground.
    assert!(!earth.ray_hits_ground(r, -0.01));
    assert!(earth.transmittance_to_top(r, -0.01).to_glam().cmpgt(Vec3::ZERO).all());
}

#[test]
fn ray_distances_reach_the_boundary_spheres() {
    let earth = AtmosphereMedium::EARTH;
    let r = earth.bottom_radius + 2.0;

    assert!((earth.distance_to_top(r, 1.0) - (earth.thickness() - 2.0)).abs() < 1e-3);
    assert!((earth.distance_to_ground(r, -1.0) - 2.0).abs() < 1e-3);

    let horizontal = (earth.top_radius * earth.top_radius - r * r).sqrt();
    assert!((earth.distance_to_top(r, 0.0) - horizontal).abs() < 1e-2);
}

#[test]
fn the_top_of_the_atmosphere_is_clear_looking_out() {
    let earth = AtmosphereMedium::EARTH;

    assert_eq!(earth.transmittance_to_top(earth.top_radius, 1.0), Vector3::ONE);
    let outside = earth.transmittance_to_top(earth.top_radius + 50.0, 0.3);
    assert!((outside.to_glam() - Vec3::ONE).abs().max_element() < 1e-6, "{outside}");
}

#[test]
fn transmittance_multiplies_along_a_ray() {
    let earth = AtmosphereMedium::EARTH;
    let r = earth.bottom_radius + 0.5;
    let mu = 0.2_f32;
    let split = 30.0;

    // The point `split` km along the ray, in its own (r, mu).
    let r_split = (split * split + 2.0 * r * mu * split + r * r).sqrt();
    let mu_split = (r * mu + split) / r_split;

    let whole = earth.transmittance_to_top(r, mu);
    let parts = earth.transmittance(r, mu, split) * earth.transmittance_to_top(r_split, mu_split);

    assert!(
        (whole - parts).abs().to_glam().max_element() < 1e-4,
        "{whole} against {parts}"
    );
}
