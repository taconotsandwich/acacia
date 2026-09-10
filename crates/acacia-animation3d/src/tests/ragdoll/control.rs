use super::*;

#[test]
fn reversal_retains_weight_and_fixed_time_completes_recovery() {
    let mut control = RagdollControl::new(7);
    assert_eq!(control.phase(), RagdollPhase::Animated);
    control.enter(1.0).unwrap();
    control.advance(0.25);
    assert_eq!(control.weight(), 0.25);
    assert!(control.owns_root_motion());
    control.recover(0.5).unwrap();
    assert_eq!(control.phase(), RagdollPhase::Recovering);
    assert_eq!(control.weight(), 0.25);
    control.advance(0.25);
    assert_eq!(control.weight(), 0.125);
    control.enter(0.5).unwrap();
    control.advance(0.5);
    assert_eq!(control.phase(), RagdollPhase::Simulated);
    assert_eq!(control.weight(), 1.0);
    control.recover(0.5).unwrap();
    control.advance(0.5);
    assert_eq!(control.phase(), RagdollPhase::Animated);
    assert!(!control.owns_root_motion());
}

#[test]
fn repeated_requests_do_not_restart_and_invalid_requests_leave_state_unchanged() {
    let mut control = RagdollControl::new(0);
    control.enter(0.4).unwrap();
    control.advance(0.2);
    control.enter(0.4).unwrap();
    control.advance(0.2);
    assert_eq!(control.phase(), RagdollPhase::Simulated);
    for duration in [f32::NAN, f32::INFINITY, -0.1] {
        let previous = control.clone();
        assert!(control.recover(duration).is_err());
        assert_eq!(control, previous);
    }
    control.recover(0.0).unwrap();
    control.advance(0.1);
    assert_eq!(control.weight(), 0.0);
    assert_eq!(control.phase(), RagdollPhase::Animated);
}
