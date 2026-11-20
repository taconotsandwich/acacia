use super::*;
use std::f32::consts::{FRAC_PI_2, PI};

const EPSILON: f32 = 0.001;

#[test]
fn pan_center() {
    let (left, right) = constant_power_pan(0.0);
    // At center, both channels should be equal (cos(PI/4) = sin(PI/4) = sqrt(2)/2)
    assert!(
        (left - right).abs() < EPSILON,
        "left ({left}) and right ({right}) should be equal at center"
    );
}

#[test]
fn pan_full_left() {
    let (left, right) = constant_power_pan(-FRAC_PI_2);
    assert!(
        (left - 1.0).abs() < EPSILON,
        "expected left=1.0, got {left}"
    );
    assert!(right.abs() < EPSILON, "expected right=0.0, got {right}");
}

#[test]
fn pan_full_right() {
    let (left, right) = constant_power_pan(FRAC_PI_2);
    assert!(left.abs() < EPSILON, "expected left=0.0, got {left}");
    assert!(
        (right - 1.0).abs() < EPSILON,
        "expected right=1.0, got {right}"
    );
}

#[test]
fn constant_power_sum_of_squares() {
    let test_angles = [-FRAC_PI_2, -PI / 4.0, 0.0, PI / 4.0, FRAC_PI_2];
    for angle in test_angles {
        let (left, right) = constant_power_pan(angle);
        let sum_sq = left * left + right * right;
        assert!(
            (sum_sq - 1.0).abs() < EPSILON,
            "at angle {angle}, left^2 + right^2 = {sum_sq}, expected 1.0"
        );
    }
}

#[test]
fn hard_pan_gains_stay_in_range_and_restore_from_a_snapshot() {
    use crate::spatial::hrtf::{HrtfSpatializer, PanningSpatializer};

    for azimuth in [FRAC_PI_2, -FRAC_PI_2] {
        let (left, right) = constant_power_pan(azimuth);
        assert!((0.0..=1.0).contains(&left), "left gain {left}");
        assert!((0.0..=1.0).contains(&right), "right gain {right}");

        let mut original = PanningSpatializer::default();
        original.set_direction(azimuth, 0.0);
        let mut bytes = Vec::new();
        original.write_snapshot(&mut bytes).unwrap();

        let mut restored = PanningSpatializer::default();
        restored.restore_snapshot(&bytes).unwrap();
        assert_eq!(original.process([1.0, 1.0]), restored.process([1.0, 1.0]));
    }
}

#[test]
fn pan_angle_center() {
    // Source directly in front of listener
    let source_pos = Vec3::new(0.0, 0.0, -5.0);
    let listener_pos = Vec3::ZERO;
    let listener_forward = Vec3::NEG_Z;
    let listener_up = Vec3::Y;
    let angle = compute_pan_angle(source_pos, listener_pos, listener_forward, listener_up);
    assert!(
        angle.abs() < EPSILON,
        "expected center angle ~0.0, got {angle}"
    );
}

#[test]
fn pan_angle_right() {
    // Source to the right of listener
    let source_pos = Vec3::new(5.0, 0.0, 0.0);
    let listener_pos = Vec3::ZERO;
    let listener_forward = Vec3::NEG_Z;
    let listener_up = Vec3::Y;
    let angle = compute_pan_angle(source_pos, listener_pos, listener_forward, listener_up);
    assert!(
        angle > 0.0,
        "source to the right should return positive angle, got {angle}"
    );
}
