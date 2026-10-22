fn request(
    kind: ControlBindingKind,
    cancel_path: Option<&str>,
    timeout_secs: f64,
) -> RebindRequest {
    RebindRequest {
        action_id: ActionId(1),
        expected_type: kind,
        cancel_path: cancel_path.map(str::to_owned),
        timeout_secs,
    }
}

fn event(path: &str, value: ActionValue) -> QueuedInputEvent {
    QueuedInputEvent {
        device_id: DeviceId(23),
        control_path: path.to_owned().into(),
        value,
    }
}

#[test]
fn mouse_motion_does_not_complete_a_rebind() {
    let paths = [
        "Mouse/Position",
        "Mouse/Delta",
        "Mouse/Scroll",
        "Mouse/ScrollDelta",
        "Mouse/PositionX",
        "Mouse/PositionY",
        "Mouse/DeltaX",
        "Mouse/DeltaY",
        "Mouse/ScrollX",
        "Mouse/ScrollY",
        "Mouse/ScrollDeltaX",
        "Mouse/ScrollDeltaY",
        "Mouse/axis/X",
        "Mouse/axis/Y",
        "Mouse/axis/DeltaX",
        "Mouse/axis/ScrollDeltaY",
        "Mouse/Position/X",
        "Mouse/Delta/Y",
        "Mouse/ScrollDelta/X",
        "Mouse/delta",
        "Mouse/scroll_delta",
    ];
    for path in paths {
        for (kind, value) in [
            (ControlBindingKind::Axis, ActionValue::Axis(1.0)),
            (
                ControlBindingKind::Vector2,
                ActionValue::Vector2([100.0, -100.0]),
            ),
        ] {
            let mut state = RebindState::new();
            state.start(request(kind, Some(path), 0.0), 0.0);
            assert_eq!(
                poll_rebind(&mut state, &[event(path, value)], 1.0),
                RebindStatus::Listening,
                "{path}"
            );
            assert!(state.is_active());
            assert_eq!(state.take_consumed(), None);
        }
    }
}

#[test]
fn mouse_buttons_remain_rebind_candidates() {
    let mut state = RebindState::new();
    state.start(request(ControlBindingKind::Button, None, 0.0), 0.0);
    assert_eq!(
        poll_rebind(&mut state, &[event("Mouse/Left", ActionValue::Bool(true))], 1.0),
        RebindStatus::Completed {
            path: "Mouse/Left".into(),
        }
    );
}

#[test]
fn stick_below_half_range_does_not_complete_a_rebind() {
    for value in [0.0, 0.1, -0.1, 0.5, -0.5] {
        let mut state = RebindState::new();
        state.start(request(ControlBindingKind::Axis, None, 0.0), 0.0);
        assert_eq!(
            poll_rebind(&mut state,
                &[event("Gamepad/LeftStickX", ActionValue::Axis(value))],
                1.0
            ),
            RebindStatus::Listening,
            "{value}"
        );
        assert_eq!(state.take_consumed(), None);
    }
    for value in [0.5001, -0.5001] {
        let mut state = RebindState::new();
        state.start(request(ControlBindingKind::Axis, None, 0.0), 0.0);
        assert_eq!(
            poll_rebind(&mut state,
                &[event("Gamepad/LeftStickX", ActionValue::Axis(value))],
                1.0
            ),
            RebindStatus::Completed {
                path: "Gamepad/LeftStickX".into(),
            }
        );
    }
}

#[test]
fn vector_candidate_uses_its_length_with_a_strict_half_range_threshold() {
    for value in [[0.0, 0.0], [0.5, 0.0], [-0.5, 0.0], [0.0, -0.5], [0.3, 0.3]] {
        let mut state = RebindState::new();
        state.start(request(ControlBindingKind::Vector2, None, 0.0), 0.0);
        assert_eq!(
            poll_rebind(&mut state,
                &[event("Gamepad/LeftStick", ActionValue::Vector2(value))],
                1.0
            ),
            RebindStatus::Listening,
            "{value:?}"
        );
    }
    let mut state = RebindState::new();
    state.start(request(ControlBindingKind::Vector2, None, 0.0), 0.0);
    assert_eq!(
        poll_rebind(&mut state,
            &[event(
                "Gamepad/LeftStick",
                ActionValue::Vector2([0.375, 0.375])
            )],
            1.0,
        ),
        RebindStatus::Completed {
            path: "Gamepad/LeftStick".into(),
        }
    );
}

#[test]
fn nonfinite_axes_are_never_candidates() {
    for (kind, value) in [
        (ControlBindingKind::Axis, ActionValue::Axis(f32::NAN)),
        (ControlBindingKind::Axis, ActionValue::Axis(f32::INFINITY)),
        (
            ControlBindingKind::Vector2,
            ActionValue::Vector2([0.0, f32::NAN]),
        ),
        (
            ControlBindingKind::Vector2,
            ActionValue::Vector2([f32::INFINITY, 0.0]),
        ),
    ] {
        let mut state = RebindState::new();
        state.start(request(kind, None, 0.0), 0.0);
        assert_eq!(
            poll_rebind(&mut state, &[event("Gamepad/LeftStick", value)], 1.0),
            RebindStatus::Listening
        );
    }
}

#[test]
fn cancel_release_is_ignored_and_cancel_press_can_have_a_different_value_kind() {
    let mut state = RebindState::new();
    state.start(
        request(ControlBindingKind::Vector2, Some("Keyboard/Escape"), 0.0),
        0.0,
    );
    assert_eq!(
        poll_rebind(&mut state, &[event("Keyboard/Escape", ActionValue::Bool(false))], 1.0),
        RebindStatus::Listening
    );
    assert!(state.is_active());
    assert_eq!(state.take_consumed(), None);
    assert_eq!(
        poll_rebind(&mut state, &[event("Keyboard/Escape", ActionValue::Bool(true))], 2.0),
        RebindStatus::Canceled
    );
    assert!(!state.is_active());
    assert_eq!(
        state.take_consumed(),
        Some((DeviceId(23), "Keyboard/Escape".into()))
    );
    assert_eq!(state.take_consumed(), None);
}

#[test]
fn axis_cancel_ignores_resting_values_and_requires_half_range() {
    let mut state = RebindState::new();
    state.start(
        request(ControlBindingKind::Button, Some("Gamepad/LeftTrigger"), 0.0),
        0.0,
    );
    for value in [0.0, 0.1, 0.5] {
        assert_eq!(
            poll_rebind(&mut state,
                &[event("Gamepad/LeftTrigger", ActionValue::Axis(value))],
                1.0
            ),
            RebindStatus::Listening
        );
    }
    assert_eq!(
        poll_rebind(&mut state,
            &[event("Gamepad/LeftTrigger", ActionValue::Axis(0.75))],
            2.0
        ),
        RebindStatus::Canceled
    );
}

#[test]
fn zero_timeout_keeps_listening_until_a_candidate_arrives() {
    let mut state = RebindState::new();
    state.start(request(ControlBindingKind::Button, None, 0.0), 3.0);
    assert_eq!(poll_rebind(&mut state, &[], 10003.0), RebindStatus::Listening);
    assert!(state.is_active());
    assert_eq!(
        poll_rebind(&mut state, &[event("Keyboard/Space", ActionValue::Bool(true))], 20003.0),
        RebindStatus::Completed {
            path: "Keyboard/Space".into(),
        }
    );
}

#[test]
fn positive_timeout_still_expires_without_consuming_a_control() {
    let mut state = RebindState::new();
    state.start(request(ControlBindingKind::Button, None, 2.0), 3.0);
    assert_eq!(poll_rebind(&mut state, &[], 5.0), RebindStatus::Listening);
    assert_eq!(
        poll_rebind(&mut state, &[event("Keyboard/Space", ActionValue::Bool(true))], 5.01),
        RebindStatus::TimedOut
    );
    assert!(!state.is_active());
    assert_eq!(state.take_consumed(), None);
}

#[test]
fn completion_records_only_the_accepted_control_for_one_consuming_read() {
    let mut state = RebindState::new();
    state.start(request(ControlBindingKind::Button, None, 0.0), 0.0);
    let mut accepted = event("Keyboard/Space", ActionValue::Bool(true));
    accepted.device_id = DeviceId(24);
    assert_eq!(
        poll_rebind(&mut state,
            &[
                event("Keyboard/Enter", ActionValue::Bool(false)),
                accepted,
                event("Mouse/Left", ActionValue::Bool(true)),
            ],
            1.0,
        ),
        RebindStatus::Completed {
            path: "Keyboard/Space".into(),
        }
    );
    assert_eq!(poll_rebind(&mut state, &[], 2.0), RebindStatus::Listening);
    assert_eq!(
        state.take_consumed(),
        Some((DeviceId(24), "Keyboard/Space".into()))
    );
    assert_eq!(state.take_consumed(), None);
}

#[test]
fn starting_or_manually_canceling_discards_old_consumption() {
    let mut state = RebindState::new();
    for restart in [true, false] {
        state.start(request(ControlBindingKind::Button, None, 0.0), 0.0);
        poll_rebind(&mut state, &[event("Keyboard/Space", ActionValue::Bool(true))], 1.0);
        if restart {
            state.start(request(ControlBindingKind::Button, None, 0.0), 2.0);
        } else {
            state.cancel();
        }
        assert_eq!(state.take_consumed(), None);
    }
}
