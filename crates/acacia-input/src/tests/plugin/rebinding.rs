fn start_u5_rebind(input: &mut InputState, action: ActionId) {
    let slot = input
        .binding_slot(
            input.primary_user(),
            action,
            "",
            0,
            crate::InputCompositePart::None,
        )
        .unwrap();
    input
        .start_rebind(
            &slot,
            crate::InputRebindOptions {
                conflicts: crate::InputConflictPolicy::Allow,
                ..Default::default()
            },
        )
        .unwrap();
}

fn u5_resource() -> InputState {
    u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
[maps.Gameplay.actions.Other]
type="Button"
[[maps.Gameplay.actions.Other.bindings]]
path="Keyboard/Enter"
"#,
    )
}

#[test]
fn mouse_motion_does_not_complete_a_rebind() {
    let mut state = crate::rebind::RebindState::new();
    state.start(
        crate::rebind::RebindRequest {
            action_id: ActionId(1),
            expected_type: crate::types::InputControlBindingKind::Vector2,
            cancel_path: None,
            timeout_secs: 10.0,
        },
        0.0,
    );
    let mut controls = ControlPathInterner::new();
    let result = state.poll(&[make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(3.0, 4.0))).intern(&mut controls)], &controls, 1.0);
    assert_eq!(result, crate::rebind::InputRebindStatus::Listening);
}

#[test]
fn stick_below_half_range_does_not_complete_a_rebind() {
    let mut state = crate::rebind::RebindState::new();
    state.start(
        crate::rebind::RebindRequest {
            action_id: ActionId(1),
            expected_type: crate::types::InputControlBindingKind::Axis,
            cancel_path: None,
            timeout_secs: 10.0,
        },
        0.0,
    );
    let mut controls = ControlPathInterner::new();
    let result = state.poll(&[make_event("Gamepad/LeftStickX", InputValue::Axis(0.25)).intern(&mut controls)], &controls, 1.0);
    assert_eq!(result, crate::rebind::InputRebindStatus::Listening);
}

#[test]
fn the_completing_press_does_not_reach_actions() {
    let mut input = u5_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let other = input.action_maps.maps["Gameplay"].actions["Other"].action_id;
    start_u5_rebind(&mut input, jump);
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Enter", InputValue::Button(true))],
    );
    assert!(!input.primary().intent_log.is_pressed(other));
    assert!(!input.primary().intent_log.is_pressed(jump));
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Enter", InputValue::Button(false))],
    );
    assert!(input.primary().pending_action_events.is_empty());
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Enter", InputValue::Button(true))],
    );
    assert!(input.primary().intent_log.is_pressed(jump));
    assert!(input.primary().intent_log.is_pressed(other));
}

#[test]
fn replacement_timeout_and_explicit_cancel_finish_each_rebind_once() {
    let mut input = u5_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = input
        .binding_slot(
            input.primary_user(),
            jump,
            "",
            0,
            crate::InputCompositePart::None,
        )
        .unwrap();
    let first = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    for timeout in [-1.0, f64::NAN] {
        let options = crate::InputRebindOptions {
            timeout,
            ..Default::default()
        };
        assert!(matches!(input.start_rebind(&slot, options), Err(crate::BindingError::InvalidTimeout)));
    }
    assert_eq!(
        input.rebind_status(first),
        Some(&crate::rebind::InputRebindStatus::Listening)
    );
    let second = input
        .start_rebind(
            &slot,
            crate::InputRebindOptions {
                timeout: 0.001,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        input.rebind_status(first),
        Some(&crate::rebind::InputRebindStatus::Canceled)
    );
    input.poll_tick(0.125).unwrap();
    assert_eq!(
        input.rebind_status(second),
        Some(&crate::rebind::InputRebindStatus::TimedOut)
    );
    let third = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    assert!(input.cancel_rebind(third));
    assert!(!input.cancel_rebind(third));
    let state = input.primary_mut();
    let events = core::mem::take(&mut state.rebind_operations.finished);
    assert_eq!(
        events.iter().map(|event| event.rebind).collect::<Vec<_>>(),
        vec![first, second, third]
    );
    input.poll_tick(0.125).unwrap();
    assert!(input.primary().rebind_operations.finished.is_empty());
}

#[test]
fn rebinds_accept_only_the_slots_scheme_and_users_eligible_devices() {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Fire]
type="Button"
[[maps.Gameplay.actions.Fire.bindings]]
scheme="Gamepad"
path="Gamepad/South"
"#,
    )
    .unwrap();
    let project = crate::config::InputConfig::from_toml(
        r#"
[input.schemes.Gamepad]
requires=["Gamepad"]
default=true
[input.schemes.KeyboardMouse]
requires=["Keyboard", "Mouse"]
"#,
    )
    .unwrap();
    let mut input = InputState::with_config(&project).unwrap();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    input.set_provider(Box::new(MockProvider::with_devices(user_test_devices())));
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(user, fire, "Gamepad", 0, crate::InputCompositePart::None)
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    users_poll(&mut input, &[(20, "Gamepad/East", InputValue::Button(true))]);
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Listening)
    );
    users_poll(&mut input, &[(10, "Gamepad/East", InputValue::Button(true))]);
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Completed {
            path: "Gamepad/East".into()
        })
    );
    assert!(!input.user(user).unwrap().intent_log.is_pressed(fire));
    assert!(input
        .raw_state
        .gamepads
        .iter()
        .any(|pad| pad.device_id == InputDeviceId(10) && pad.connected));
}

#[test]
fn settings_reload_cancels_the_active_rebind_once() {
    let mut input = u5_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = input
        .binding_slot(
            input.primary_user(),
            jump,
            "",
            0,
            crate::InputCompositePart::None,
        )
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    input
        .reload_config(&crate::config::InputConfig::from_toml("[input]").unwrap())
        .unwrap();
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Canceled)
    );
    assert_eq!(input.primary().rebind_operations.finished.len(), 1);
    input
        .reload_config(&crate::config::InputConfig::from_toml("[input]").unwrap())
        .unwrap();
    assert_eq!(input.primary().rebind_operations.finished.len(), 1);
}

#[test]
fn vector_rebind_uses_real_stick_axes_and_suppresses_alias_actions() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let slot = input
        .binding_slot(user, movement, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/RightStickX", InputValue::Axis(0.4))],
    );
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Listening)
    );
    users_poll(
        &mut input,
        &[(10, "Gamepad/RightStickY", InputValue::Axis(0.4))],
    );
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Completed {
            path: "Gamepad/RightStick".into()
        })
    );
    assert_eq!(input.binding_path(&slot).unwrap(), "Gamepad/RightStick");
    assert!(!input.user(user).unwrap().intent_log.is_pressed(movement));
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/RightStickX", InputValue::Axis(0.1)),
            (10, "Gamepad/RightStickY", InputValue::Axis(0.1)),
        ],
    );
    assert!(!input.user(user).unwrap().intent_log.is_pressed(movement));
    assert!(input.user(user).unwrap().pending_action_events.is_empty());
    users_poll(
        &mut input,
        &[(10, "Gamepad/RightStickX", InputValue::Axis(0.75))],
    );
    assert!(input.user(user).unwrap().intent_log.is_pressed(movement));
}

#[test]
fn consumed_control_follows_a_device_to_its_new_owner_until_rearmed() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(first, fire, "", 0, crate::InputCompositePart::None)
        .unwrap();
    input
        .start_rebind(
            &slot,
            crate::InputRebindOptions {
                conflicts: crate::InputConflictPolicy::Allow,
                ..Default::default()
            },
        )
        .unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    assert_eq!(
        input.user(first).unwrap().last_rebind_status,
        Some(crate::rebind::InputRebindStatus::Completed {
            path: "Gamepad/South".into()
        })
    );
    input.pair(second, InputDeviceId(10)).unwrap();
    users_poll(&mut input, &[]);
    assert!(!input.user(second).unwrap().intent_log.is_pressed(fire));
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(false))],
    );
    assert!(input.user(second).unwrap().pending_action_events.is_empty());
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    assert!(input.user(second).unwrap().intent_log.is_pressed(fire));
}

#[test]
fn injected_users_do_not_capture_or_time_out_live_rebinds() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(user, fire, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let handle = input
        .start_rebind(
            &slot,
            crate::InputRebindOptions {
                timeout: 0.001,
                ..Default::default()
            },
        )
        .unwrap();
    input
        .inject_frame_input(
            user,
            FrameInput {
                delta_actions: Vec::new(),
                frame: 1,
                timestamp: 0.125,
                actions: vec![],
                actuated: vec![],
            },
        )
        .unwrap();
    users_poll(&mut input, &[(10, "Gamepad/East", InputValue::Button(true))]);
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Listening)
    );
    assert_eq!(input.binding_path(&slot).unwrap(), "Gamepad/South");
}

#[test]
fn asset_replacement_and_user_removal_cancel_active_operations() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(user, fire, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    let empty = crate::config::InputConfig::from_asset_toml("[maps]").unwrap();
    let prepared = input.prepare_asset_maps("fixture", &empty).unwrap();
    input.apply_prepared_asset_maps(prepared);
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Canceled)
    );
    assert_eq!(
        input.user(user).unwrap().rebind_operations.finished.len(),
        1
    );
    assert!(!input.action_maps.maps.contains_key("Gameplay"));
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    let action = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(user, action, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let next = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    input.remove_user(user).unwrap();
    assert!(
        input
            .pending_rebind_finished
            .iter()
            .any(|event| event.rebind == next
                && event.status == crate::rebind::InputRebindStatus::Canceled)
    );
}

#[test]
fn usage_slots_can_be_overridden_saved_and_reset() {
    let mut input = u4_resource(r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Accept]
type="Button"
[[maps.Gameplay.actions.Accept.bindings]]
id="primary"
usage="Submit"
"#);
    let action = input.action_maps.maps["Gameplay"].actions["Accept"].action_id;
    let slot = input.binding_slot(input.primary_user(), action, "", 0,
        crate::InputCompositePart::None).expect("usage is a binding slot");
    assert_eq!(input.binding_default_path(&slot).unwrap(), "");
    input.override_binding(&slot, "Keyboard/Enter").unwrap();
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Enter");
    let saved = input.save_binding_overrides(input.primary_user()).unwrap();
    assert!(saved.to_toml().contains("Gameplay/Accept@#primary"));
    poll_button_events(&mut input, vec![make_event("Keyboard/Enter", InputValue::Button(true))]);
    assert!(input.primary().intent_log.is_pressed(action));
    input.reset_binding(&slot).unwrap();
    assert!(!input.binding_is_overridden(&slot).unwrap());
}

#[test]
fn the_ui_hides_a_captured_control_until_its_release() {
    let enter = std::collections::BTreeSet::from(["Keyboard/Enter".to_owned()]);
    let none = std::collections::BTreeSet::new();
    let hidden = |input: &InputState| {
        let captured = input.ui_captured_controls();
        (
            captured.held.into_iter().collect::<std::collections::BTreeSet<_>>(),
            captured.pressed.into_iter().collect::<std::collections::BTreeSet<_>>(),
        )
    };
    let press = |pressed| vec![make_event("Keyboard/Enter", InputValue::Button(pressed))];
    let mut input = u5_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    start_u5_rebind(&mut input, jump);

    poll_button_events(&mut input, press(true));
    assert_eq!(hidden(&input), (none.clone(), enter.clone()));
    poll_button_events(&mut input, vec![]);
    assert_eq!(hidden(&input), (enter.clone(), none.clone()));
    poll_button_events(&mut input, press(false));
    assert_eq!(
        hidden(&input),
        (enter, none.clone()),
        "the frame that lets go still has the release to hide"
    );
    poll_button_events(&mut input, press(true));
    assert_eq!(hidden(&input), (none.clone(), none));
}
