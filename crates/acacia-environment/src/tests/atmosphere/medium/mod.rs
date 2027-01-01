use acacia_core::engine::ToGlam;
use glam::Vec3;

use super::*;

fn assert_close(actual: Vec3, expected: Vec3, tolerance: f32) {
    assert!(
        (actual - expected).abs().max_element() <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

#[test]
fn ground_extinction_sums_both_scatterings_and_aerosol_absorption() {
    let earth = AtmosphereMedium::EARTH;
    let sample = earth.sample(0.0);

    assert_close(
        sample.rayleigh_scattering.to_glam(),
        earth.rayleigh_scattering.to_glam(),
        0.0,
    );
    assert_close(sample.mie_scattering.to_glam(), earth.mie_scattering.to_glam(), 0.0);
    assert_close(
        sample.extinction.to_glam(),
        (earth.rayleigh_scattering + earth.mie_scattering + earth.mie_absorption).to_glam(),
        1e-9,
    );
}

#[test]
fn molecules_and_aerosols_thin_out_by_their_scale_heights() {
    let earth = AtmosphereMedium::EARTH;

    assert!((earth.rayleigh_density(earth.rayleigh_scale_height) - (-1.0f32).exp()).abs() < 1e-6);
    assert!((earth.mie_density(2.0 * earth.mie_scale_height) - (-2.0f32).exp()).abs() < 1e-6);
    assert_eq!(earth.rayleigh_density(-5.0), 1.0);
}

#[test]
fn ozone_rises_linearly_to_its_peak_and_falls_back_to_zero() {
    let earth = AtmosphereMedium::EARTH;

    assert_eq!(earth.ozone_density(0.0), 0.0);
    assert_eq!(earth.ozone_density(10.0), 0.0);
    assert!((earth.ozone_density(17.5) - 0.5).abs() < 1e-6);
    assert_eq!(earth.ozone_density(25.0), 1.0);
    assert!((earth.ozone_density(32.5) - 0.5).abs() < 1e-6);
    assert_eq!(earth.ozone_density(40.0), 0.0);

    let sample = earth.sample(25.0);
    let without_ozone =
        sample.rayleigh_scattering + sample.mie_scattering + earth.mie_absorption * earth.mie_density(25.0);
    assert_close(
        (sample.extinction - without_ozone).to_glam(),
        earth.ozone_absorption.to_glam(),
        1e-9,
    );
}

#[test]
fn earth_spans_a_hundred_kilometres_of_atmosphere() {
    assert_eq!(AtmosphereMedium::EARTH.thickness(), 100.0);
    assert_eq!(AtmosphereMedium::default(), AtmosphereMedium::EARTH);
}
