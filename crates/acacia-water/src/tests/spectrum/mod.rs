use std::f32::consts::{PI, TAU};

use glam::Vec2;

use super::*;

fn open_sea() -> WaveSpectrum {
    WaveSpectrum::new(10.0, Vec2::X, 100_000.0)
}

#[test]
fn energy_peaks_at_the_fetch_limited_frequency() {
    let sea = open_sea();
    let peak = sea.peak_frequency();
    let expected = 22.0 * (GRAVITY * GRAVITY / (10.0 * 100_000.0)).cbrt();
    assert!((peak - expected).abs() < 1e-5);

    let strongest = (0..2000)
        .map(|step| peak * (0.5 + 1.5 * step as f32 / 2000.0))
        .max_by(|a, b| sea.frequency_density(*a).total_cmp(&sea.frequency_density(*b)))
        .unwrap();
    assert!((strongest - peak).abs() < 0.01 * peak, "{strongest} against {peak}");

    let unenhanced = WaveSpectrum {
        peak_enhancement: 1.0,
        ..sea
    };
    let ratio = sea.frequency_density(peak) / unenhanced.frequency_density(peak);
    assert!((ratio - sea.peak_enhancement).abs() < 1e-4, "ratio {ratio}");
}

#[test]
fn spreading_is_normalised_over_the_circle_and_follows_the_wind() {
    let sea = open_sea();
    let peak = sea.peak_frequency();
    for ratio in [0.7, 1.0, 1.3, 2.5] {
        let omega = ratio * peak;
        let steps = 4000;
        let step = 2.0 * PI / steps as f32;
        let integral: f32 = (0..steps)
            .map(|index| sea.spreading(omega, -PI + (index as f32 + 0.5) * step) * step)
            .sum();
        assert!((integral - 1.0).abs() < 1e-3, "ratio {ratio}: {integral}");
        assert!(sea.spreading(omega, 0.0) > sea.spreading(omega, 0.5));
        assert!((sea.spreading(omega, 0.4) - sea.spreading(omega, -0.4)).abs() < 1e-6);
    }
    let expected_beta_13 = 2.28 * 1.3_f32.powf(-1.3);
    let expected_headwind = expected_beta_13 / (2.0 * (expected_beta_13 * PI).tanh());
    assert!((sea.spreading(1.3 * peak, 0.0) - expected_headwind).abs() < 1e-5);
}

#[test]
fn the_wavenumber_spectrum_holds_the_same_variance_as_the_frequency_spectrum() {
    let sea = WaveSpectrum::new(8.0, Vec2::new(1.0, 1.0), 50_000.0);
    let total = sea.height_variance(0.0, f32::INFINITY);

    // Polar midpoint sums over the plane, out to where the tail no longer
    // matters at this tolerance.
    let peak_k = sea.peak_frequency().powi(2) / GRAVITY;
    let (radial_steps, angular_steps) = (6000, 180);
    let k_step = 40.0 * peak_k / radial_steps as f32;
    let angle_step = 2.0 * PI / angular_steps as f32;
    let mut sum = 0.0f64;
    for radial in 0..radial_steps {
        let k = (radial as f32 + 0.5) * k_step;
        for angular in 0..angular_steps {
            let angle = (angular as f32 + 0.5) * angle_step;
            let vector = Vec2::new(angle.cos(), angle.sin()) * k;
            sum += f64::from(sea.wavenumber_density(vector) * k * k_step * angle_step);
        }
    }
    let sum = sum as f32;
    assert!((sum - total).abs() < 0.01 * total, "{sum} against {total}");
}

#[test]
fn a_ten_metre_per_second_wind_raises_a_two_metre_sea() {
    let significant_height = 4.0 * open_sea().height_variance(0.0, f32::INFINITY).sqrt();
    assert!((1.5..3.0).contains(&significant_height), "{significant_height}");
}

#[test]
fn more_wind_or_fetch_raises_longer_higher_waves() {
    let sea = open_sea();
    let windier = WaveSpectrum::new(15.0, Vec2::X, 100_000.0);
    let longer = WaveSpectrum::new(10.0, Vec2::X, 300_000.0);
    let variance = |spectrum: &WaveSpectrum| spectrum.height_variance(0.0, f32::INFINITY);

    assert!(windier.peak_frequency() < sea.peak_frequency());
    assert!(longer.peak_frequency() < sea.peak_frequency());
    assert!(variance(&windier) > variance(&sea));
    assert!(variance(&longer) > variance(&sea));
}

#[test]
fn band_variances_add_up_to_the_whole() {
    let sea = open_sea();
    let whole = sea.height_variance(0.0, f32::INFINITY);
    let parts = sea.height_variance(0.0, 0.1) + sea.height_variance(0.1, 0.5) + sea.height_variance(0.5, f32::INFINITY);
    assert!((whole - parts).abs() < 1e-3 * whole, "{whole} against {parts}");
    assert_eq!(sea.wavenumber_density(Vec2::ZERO), 0.0);
    assert_eq!(sea.frequency_density(0.0), 0.0);
}

#[test]
fn weighted_variance_scales_each_wave_by_its_weight() {
    let sea = open_sea();
    let (low, high) = (0.05, 1.0);
    let plain = sea.height_variance(low, high);
    let unit = sea.weighted_height_variance(low, high, |_| 1.0);
    assert!((unit - plain).abs() < 1e-4 * plain, "{unit} against {plain}");

    // Weighting by a step keeps exactly the waves past it.
    let split = 0.3;
    let upper = sea.weighted_height_variance(low, high, |k| if k >= split { 1.0 } else { 0.0 });
    let expected = sea.height_variance(split, high);
    assert!((upper - expected).abs() < 1e-2 * expected, "{upper} against {expected}");
}

#[test]
fn zero_wind_carries_no_wave_energy() {
    let spectrum = WaveSpectrum::new(0.0, glam::Vec2::X, 100_000.0);
    assert_eq!(spectrum.frequency_density(spectrum.peak_frequency()), 0.0);
    assert_eq!(spectrum.height_variance(0.0, f32::INFINITY), 0.0);
}

#[test]
fn peak_enhancement_width_scales_with_peak_frequency() {
    // Wind and fetch with peak frequency far from 1 rad/s so multiplying
    // and dividing by `peak` separate on both flanks of the peak.
    let sea = WaveSpectrum::new(2.0, Vec2::X, 1_000.0);
    let unenhanced = WaveSpectrum {
        peak_enhancement: 1.0,
        ..sea
    };
    let peak = sea.peak_frequency();
    assert!(peak > 5.0, "expected high peak frequency, got {peak}");
    let expected_at_one_sigma = sea.peak_enhancement.powf((-0.5_f32).exp());
    for factor in [1.0 - 0.07, 1.0 + 0.09] {
        let omega = factor * peak;
        let ratio = sea.frequency_density(omega) / unenhanced.frequency_density(omega);
        assert!(
            (ratio - expected_at_one_sigma).abs() < 1e-4,
            "at {factor} * peak ({omega}): {ratio} against {expected_at_one_sigma}"
        );
    }
}

#[test]
fn tail_variance_integrates_the_omega_to_minus_five_tail() {
    let sea = open_sea();
    let tail_omega = 60.0 * sea.peak_frequency();
    let k_low = tail_omega * tail_omega / GRAVITY;
    let upper_omega = 120.0 * sea.peak_frequency();
    let k_high = upper_omega * upper_omega / GRAVITY;

    let finite_band = sea.height_variance(k_low, k_high);
    let numerical = sea.weighted_height_variance(k_low, k_high, |_| 1.0);
    assert!(
        (finite_band - numerical).abs() < 1e-3 * numerical,
        "{finite_band} against {numerical}"
    );

    let infinite_tail = sea.height_variance(k_low, f32::INFINITY);
    let expected_infinite = sea.frequency_density(tail_omega) * tail_omega / 4.0;
    assert!(
        (infinite_tail - expected_infinite).abs() < 1e-4 * expected_infinite,
        "{infinite_tail} against {expected_infinite}"
    );
}

#[test]
fn spreading_wraps_angles_periodically_around_the_circle() {
    let sea = open_sea();
    let omega = 1.3 * sea.peak_frequency();
    let beta = 2.28 * 1.3_f32.powf(-1.3);
    let expected_at = |angle: f32| {
        let sech = 1.0 / (beta * angle).cosh();
        beta / (2.0 * (beta * PI).tanh()) * sech * sech
    };
    for (wrapped, base) in [
        (0.4, 0.4),
        (1.0, 1.0),
        (1.5 * PI, -0.5 * PI),
        (2.5 * PI, 0.5 * PI),
        (-2.5 * PI, -0.5 * PI),
        (1.0 + TAU, 1.0),
        (1.0 - TAU, 1.0),
    ] {
        let actual = sea.spreading(omega, wrapped);
        let expected = expected_at(base);
        assert!(
            (actual - expected).abs() < 1e-5,
            "angle {wrapped} vs {base}: {actual} against {expected}"
        );
    }
}
