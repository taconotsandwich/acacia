use super::*;

#[test]
fn sunny_16_has_expected_ev100() {
    let ev100 = ExposureSettings::ev100_from_aperture_shutter_iso(16.0, 1.0 / 100.0, 100.0);
    assert!((ev100 - 14.643856).abs() < 1e-3);
}

#[test]
fn default_exposure_matches_shipped_photometric_value() {
    let exposure = ExposureSettings::default();
    let expected_multiplier = 1.0 / (1.2 * 2f32.powi(15));
    assert_eq!(exposure.ev100, 15.0);
    assert!(
        (exposure.exposure_multiplier() - expected_multiplier).abs() < expected_multiplier * 1e-6
    );
}

#[test]
fn default_exposure_renders_daylight_near_middle_grey() {
    let luminance = 100_000.0 * 0.18 / std::f32::consts::PI;
    let exposed_luminance = luminance * ExposureSettings::default().exposure_multiplier();
    assert!((exposed_luminance - 0.146).abs() < 0.005);
}

#[test]
fn positive_one_stop_compensation_doubles_exposure() {
    let baseline = ExposureSettings::default();
    let compensated = ExposureSettings {
        compensation: 1.0,
        ..baseline
    };
    assert!(
        (compensated.exposure_multiplier() - baseline.exposure_multiplier() * 2.0).abs() < 1e-6
    );
}
