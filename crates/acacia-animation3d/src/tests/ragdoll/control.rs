use super::*;

#[test]
fn reversal_retains_weight_and_fixed_time_completes_recovery() {
    let mut control = RagdollControl::default();
    assert_eq!(control.phase(), RagdollPhase::Animated);
    control.begin_transition(true, 1.0);
    control.advance(0.25);
    assert_eq!(control.weight(), 0.25);
    assert!(control.owns_root_motion());
    control.begin_transition(false, 0.5);
    assert_eq!(control.phase(), RagdollPhase::Recovering);
    assert_eq!(control.weight(), 0.25);
    control.advance(0.25);
    assert_eq!(control.weight(), 0.125);
    control.begin_transition(true, 0.5);
    control.advance(0.5);
    assert_eq!(control.phase(), RagdollPhase::Simulated);
    assert_eq!(control.weight(), 1.0);
    control.begin_transition(false, 0.5);
    control.advance(0.5);
    assert_eq!(control.phase(), RagdollPhase::Animated);
    assert!(!control.owns_root_motion());
}

#[test]
fn repeated_requests_do_not_restart_and_only_finite_nonnegative_durations_time_one() {
    let mut control = RagdollControl::default();
    control.begin_transition(true, 0.4);
    control.advance(0.2);
    control.begin_transition(true, 0.4);
    control.advance(0.2);
    assert_eq!(control.phase(), RagdollPhase::Simulated);
    for duration in [f32::NAN, f32::INFINITY, -0.1] {
        assert!(!RagdollControl::valid_transition_seconds(duration));
    }
    for duration in [0.0, 0.5] {
        assert!(RagdollControl::valid_transition_seconds(duration));
    }
    control.begin_transition(false, 0.0);
    control.advance(0.1);
    assert_eq!(control.weight(), 0.0);
    assert_eq!(control.phase(), RagdollPhase::Animated);
}
