use std::f32::consts::FRAC_1_SQRT_2;

use super::*;

#[test]
fn gain_uses_decibels() {
    let mut gain = Gain::new();
    assert!(gain.set_param(Gain::GAIN_DB, (-6.0).into()));
    let mut buffer = [1.0];
    gain.process(&mut buffer, 1, 1, 48_000, None);
    assert!((buffer[0] - 10f32.powf(-6.0 / 20.0)).abs() < 1e-6);
}

#[test]
fn pan_uses_a_constant_power_stereo_law() {
    let mut pan = Pan::new();
    let mut center = [1.0, 1.0];
    pan.process(&mut center, 1, 2, 48_000, None);
    assert!((center[0] - FRAC_1_SQRT_2).abs() < 1e-6);
    assert!((center[1] - FRAC_1_SQRT_2).abs() < 1e-6);
    assert!((center[0].powi(2) + center[1].powi(2) - 1.0).abs() < 1e-6);

    assert!(pan.set_param(Pan::PAN, (-1.0).into()));
    let mut left = [1.0, 1.0];
    pan.process(&mut left, 1, 2, 48_000, None);
    assert!((left[0] - 1.0).abs() < 1e-6);
    assert!(left[1].abs() < 1e-6);
}

#[test]
fn pan_passes_non_stereo_audio_through() {
    let mut pan = Pan::new();
    assert!(pan.set_param(Pan::PAN, (1.0).into()));
    let mut mono = [0.25, -0.5];
    pan.process(&mut mono, 2, 1, 48_000, None);
    assert_eq!(mono, [0.25, -0.5]);
}
