use super::*;
use proptest::prelude::*;

const EPSILON: f32 = 0.001;
const SPEED_OF_SOUND: f32 = 343.0;

proptest! {
    #[test]
    fn doppler_clamping_proptest(
        source_vx in -2000.0f32..2000.0f32,
        source_vy in -2000.0f32..2000.0f32,
        listener_vx in -2000.0f32..2000.0f32,
        listener_vy in -2000.0f32..2000.0f32,
    ) {
        let pitch = doppler_pitch(
            Vec3::new(100.0, 0.0, 0.0),
            Vec3::new(source_vx, source_vy, 0.0),
            Vec3::ZERO,
            Vec3::new(listener_vx, listener_vy, 0.0),
            SPEED_OF_SOUND,
        );
        prop_assert!(
            (0.5..=2.0).contains(&pitch),
            "pitch {pitch} outside clamped [0.5, 2.0] with source_v=({source_vx},{source_vy}) listener_v=({listener_vx},{listener_vy})"
        );
    }
}

#[test]
fn stationary() {
    let pitch = doppler_pitch(
        Vec3::new(10.0, 0.0, 0.0),
        Vec3::ZERO,
        Vec3::ZERO,
        Vec3::ZERO,
        SPEED_OF_SOUND,
    );
    assert!(
        (pitch - 1.0).abs() < EPSILON,
        "expected 1.0 for stationary, got {pitch}"
    );
}

#[test]
fn approaching() {
    // Source is at (100, 0, 0), moving toward listener at origin with velocity (-50, 0, 0).
    // direction = (1,0,0), v_source = -50. Formula: c / (c + (-50)) = c/(c-50) > 1.
    let pitch = doppler_pitch(
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(-50.0, 0.0, 0.0),
        Vec3::ZERO,
        Vec3::ZERO,
        SPEED_OF_SOUND,
    );
    assert!(
        pitch > 1.0,
        "approaching source should yield pitch > 1.0, got {pitch}"
    );
}

#[test]
fn receding() {
    // Source is at (100, 0, 0), moving away from listener at origin with velocity (50, 0, 0).
    // direction = (1,0,0), v_source = 50. Formula: c / (c + 50) = c/(c+50) < 1.
    let pitch = doppler_pitch(
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(50.0, 0.0, 0.0),
        Vec3::ZERO,
        Vec3::ZERO,
        SPEED_OF_SOUND,
    );
    assert!(
        pitch < 1.0,
        "receding source should yield pitch < 1.0, got {pitch}"
    );
}

#[test]
fn clamped_high() {
    // Source approaching at near-sonic speed; pitch must not exceed 2.0
    let pitch = doppler_pitch(
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(-340.0, 0.0, 0.0),
        Vec3::ZERO,
        Vec3::ZERO,
        SPEED_OF_SOUND,
    );
    assert!(pitch <= 2.0, "pitch must be clamped to 2.0, got {pitch}");
}

#[test]
fn clamped_low() {
    // Source receding at extreme speed; pitch must not go below 0.5
    let pitch = doppler_pitch(
        Vec3::new(100.0, 0.0, 0.0),
        Vec3::new(10_000.0, 0.0, 0.0),
        Vec3::ZERO,
        Vec3::ZERO,
        SPEED_OF_SOUND,
    );
    assert!(pitch >= 0.5, "pitch must be clamped to 0.5, got {pitch}");
}
