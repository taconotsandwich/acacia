use super::*;

#[test]
fn default_state_has_no_touches() {
    let state = TouchState::new();
    assert_eq!(state.touch_count, 0);
    for finger in &state.fingers {
        assert_eq!(finger.phase, None);
        assert_eq!(finger.position, [0.0, 0.0]);
        assert_eq!(finger.delta, [0.0, 0.0]);
        assert_eq!(finger.pressure, 0.0);
        assert_eq!(finger.radius, 0.0);
        assert_eq!(finger.id, 0);
    }
}

#[test]
fn default_impl_matches_new() {
    let a = TouchState::new();
    let b = TouchState::default();
    assert_eq!(a.touch_count, b.touch_count);
    assert_eq!(a.fingers[0].phase, b.fingers[0].phase);
}

#[test]
fn begin_frame_clears_delta() {
    let mut state = TouchState::new();
    state.fingers[0].delta = [5.0, 3.0];
    state.fingers[0].phase = Some(TouchPhase::Stationary);
    state.begin_frame();
    assert_eq!(state.fingers[0].delta, [0.0, 0.0]);
}

#[test]
fn begin_frame_transitions_ended_to_none() {
    let mut state = TouchState::new();
    state.fingers[0].phase = Some(TouchPhase::Ended);
    state.begin_frame();
    assert_eq!(state.fingers[0].phase, None);
}

#[test]
fn begin_frame_transitions_canceled_to_none() {
    let mut state = TouchState::new();
    state.fingers[0].phase = Some(TouchPhase::Canceled);
    state.begin_frame();
    assert_eq!(state.fingers[0].phase, None);
}

#[test]
fn begin_frame_transitions_began_to_stationary() {
    let mut state = TouchState::new();
    state.fingers[0].phase = Some(TouchPhase::Began);
    state.begin_frame();
    assert_eq!(state.fingers[0].phase, Some(TouchPhase::Stationary));
}

#[test]
fn begin_frame_transitions_moved_to_stationary() {
    let mut state = TouchState::new();
    state.fingers[0].phase = Some(TouchPhase::Moved);
    state.begin_frame();
    assert_eq!(state.fingers[0].phase, Some(TouchPhase::Stationary));
}

#[test]
fn begin_frame_keeps_stationary_as_stationary() {
    let mut state = TouchState::new();
    state.fingers[0].phase = Some(TouchPhase::Stationary);
    state.begin_frame();
    assert_eq!(state.fingers[0].phase, Some(TouchPhase::Stationary));
}

#[test]
fn begin_frame_keeps_none_as_none() {
    let mut state = TouchState::new();
    state.begin_frame();
    assert_eq!(state.fingers[0].phase, None);
}

#[test]
fn primary_position_returns_finger0_when_touching() {
    let mut state = TouchState::new();
    state.touch_count = 1;
    state.fingers[0].position = [100.0, 200.0];
    state.fingers[0].phase = Some(TouchPhase::Began);
    assert_eq!(state.primary_position(), [100.0, 200.0]);
}

#[test]
fn primary_position_returns_zero_when_no_touches() {
    let state = TouchState::new();
    assert_eq!(state.primary_position(), [0.0, 0.0]);
}

#[test]
fn begin_frame_affects_all_fingers() {
    let mut state = TouchState::new();
    for finger in &mut state.fingers {
        finger.phase = Some(TouchPhase::Began);
        finger.delta = [1.0, 2.0];
    }
    state.begin_frame();
    for finger in &state.fingers {
        assert_eq!(finger.phase, Some(TouchPhase::Stationary));
        assert_eq!(finger.delta, [0.0, 0.0]);
    }
}

#[test]
fn finger_state_default_has_zero_values() {
    let finger = Touch::default();
    assert_eq!(finger.id, 0);
    assert_eq!(finger.position, [0.0, 0.0]);
    assert_eq!(finger.delta, [0.0, 0.0]);
    assert_eq!(finger.pressure, 0.0);
    assert_eq!(finger.radius, 0.0);
    assert_eq!(finger.phase, None);
}

#[test]
fn primary_touch_skips_an_inactive_slot_zero() {
    let mut state = TouchState::new();
    state.fingers[0].position = [90.0, 80.0];
    state.fingers[3].position = [10.0, 20.0];
    state.fingers[3].phase = Some(TouchPhase::Moved);
    state.touch_count = 1;
    for phase in [None, Some(TouchPhase::Ended), Some(TouchPhase::Canceled)] {
        state.fingers[0].phase = phase;
        assert_eq!(state.primary_position(), [10.0, 20.0]);
    }
    state.fingers[3].phase = Some(TouchPhase::Ended);
    assert_eq!(state.primary_position(), [0.0, 0.0]);
    state.fingers[0].phase = Some(TouchPhase::Began);
    assert_eq!(state.primary_position(), [90.0, 80.0]);
}

#[test]
fn a_phase_control_value_names_the_phase_or_no_contact() {
    let phases = [
        (0.0, None),
        (1.0, Some(TouchPhase::Began)),
        (2.0, Some(TouchPhase::Moved)),
        (3.0, Some(TouchPhase::Stationary)),
        (4.0, Some(TouchPhase::Ended)),
        (5.0, Some(TouchPhase::Canceled)),
    ];
    for (value, phase) in phases {
        assert_eq!(phase_from_control(value), phase);
        assert_eq!(phase_control_value(phase), value);
    }
    assert_eq!(phase_from_control(6.0), None);
    assert_eq!(phase_from_control(-1.0), None);
}

#[test]
fn a_slot_set_free_leaves_the_contacts() {
    let mut state = TouchState::new();
    state.set_phase(2, Some(TouchPhase::Began));
    assert_eq!(state.fingers[2].phase, Some(TouchPhase::Began));
    assert_eq!(state.touch_count, 1);
    state.set_phase(2, None);
    assert_eq!(state.fingers[2].phase, None);
    assert_eq!(state.touch_count, 0);
    state.set_phase(MAX_FINGERS, Some(TouchPhase::Began));
    assert_eq!(state.touch_count, 0);
}
