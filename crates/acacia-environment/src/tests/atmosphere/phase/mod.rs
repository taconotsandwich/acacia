use std::f32::consts::PI;

use super::*;

/// Integral of a phase function over the sphere, by the midpoint rule in the
/// cosine of the scattering angle.
fn sphere_integral(phase: impl Fn(f32) -> f32) -> f32 {
    const STEPS: u32 = 20_000;
    let step = 2.0 / STEPS as f32;
    let sum: f64 = (0..STEPS)
        .map(|index| f64::from(phase(-1.0 + (index as f32 + 0.5) * step)))
        .sum();
    (sum * f64::from(step) * f64::from(2.0 * PI)) as f32
}

#[test]
fn rayleigh_phase_is_normalised_over_the_sphere() {
    assert!((sphere_integral(rayleigh_phase) - 1.0).abs() < 1e-4);
}

#[test]
fn mie_phase_is_normalised_over_the_sphere_for_any_asymmetry() {
    for g in [-0.5, 0.0, 0.5, 0.8] {
        let integral = sphere_integral(|cos_theta| mie_phase(cos_theta, g));
        assert!((integral - 1.0).abs() < 1e-3, "g = {g}: {integral}");
    }
}

#[test]
fn positive_mie_asymmetry_scatters_forward() {
    assert!(mie_phase(1.0, 0.8) > 100.0 * mie_phase(-1.0, 0.8));
}

#[test]
fn symmetric_mie_scattering_is_rayleigh_scattering() {
    for cos_theta in [-1.0, -0.3, 0.0, 0.6, 1.0] {
        assert!((mie_phase(cos_theta, 0.0) - rayleigh_phase(cos_theta)).abs() < 1e-7);
    }
}

#[test]
fn mie_phase_matches_analytic_values_near_both_asymmetry_limits() {
    let nearest_to_one = f32::from_bits(1.0_f32.to_bits() - 1);
    for magnitude in [0.999, 0.9999, nearest_to_one] {
        for sign in [-1.0, 1.0] {
            let g = sign * magnitude;
            for cos_theta in [-1.0, -nearest_to_one, 0.0, nearest_to_one, 1.0] {
                let actual = f64::from(mie_phase(cos_theta, g));
                let cosine = f64::from(cos_theta);
                let asymmetry = f64::from(g);
                let squared = asymmetry * asymmetry;
                let denominator = 1.0 + squared - 2.0 * asymmetry * cosine;
                let expected =
                    3.0 / (8.0 * std::f64::consts::PI) * (1.0 - squared) * (1.0 + cosine * cosine)
                        / ((2.0 + squared) * denominator * denominator.sqrt());
                let relative_error = (actual - expected).abs() / expected;
                assert!(
                    actual.is_finite() && relative_error < 2e-6,
                    "g = {g}, cos_theta = {cos_theta}: {actual} against {expected}"
                );
            }
        }
    }
}
