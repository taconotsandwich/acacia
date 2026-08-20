use super::*;
use crate::skeleton::BoneTransform;

fn make_pose(translations: &[Vec3]) -> PoseBuffer {
    PoseBuffer {
        transforms: translations
            .iter()
            .map(|&tr| BoneTransform {
                translation: tr,
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            })
            .collect(),
    }
}

#[test]
fn test_decay_converges_to_zero() {
    let initial = 10.0;
    let duration = 0.5;
    let decay_rate = 5.0 / duration;
    let val = decay_value(initial, 0.0, decay_rate, duration);
    // With decay_rate = 5/duration and zero velocity, the value at t=duration
    // is a*(1+5)*e^{-5} ≈ 0.04*a, so we check < 5% of initial.
    assert!(
        val.abs() < 0.05 * initial.abs(),
        "expected near-zero, got {val}"
    );
}

#[test]
fn test_decay_monotone_decrease() {
    let initial: f32 = 5.0;
    let duration = 0.5;
    let decay_rate = 5.0 / duration;
    let steps = 20;
    let dt = duration / steps as f32;
    let mut prev = initial.abs();
    for step in 1..=steps {
        let t = dt * step as f32;
        let val = decay_value(initial, 0.0, decay_rate, t).abs();
        assert!(
            val <= prev + 1e-6,
            "non-monotone at step {step}: {val} > {prev}"
        );
        prev = val;
    }
}

#[test]
fn test_onset_captures_offset() {
    let prev = make_pose(&[Vec3::new(3.0, 0.0, 0.0)]);
    let target = make_pose(&[Vec3::new(1.0, 0.0, 0.0)]);

    let mut state = InertializationState::new(1);
    state.onset(&prev, &target, 0.5, 0.016);

    let off = state.bones[0].translation_offset;
    assert!(
        (off - Vec3::new(2.0, 0.0, 0.0)).length() < 1e-5,
        "expected (2,0,0), got {off:?}"
    );
    assert!(state.is_active());
}

#[test]
fn test_inactive_apply_is_noop() {
    let state = InertializationState::new(1);
    assert!(!state.is_active());

    let mut target = make_pose(&[Vec3::new(1.0, 2.0, 3.0)]);
    let before = target.transforms[0].translation;
    state.apply(&mut target);
    assert_eq!(target.transforms[0].translation, before);
}

#[test]
fn test_tick_deactivates() {
    let mut state = InertializationState::new(1);
    state.remaining_time = 0.3;
    state.duration = 0.3;
    assert!(state.is_active());

    // Tick past the duration.
    let still_active = state.tick(0.5);
    assert!(!still_active);
    assert_eq!(state.remaining_time, 0.0);
}
