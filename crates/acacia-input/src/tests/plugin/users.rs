fn users_fixture() -> InputState {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
path = "Gamepad/LeftStick"
[maps.Gameplay.actions.Fire]
type = "Button"
[[maps.Gameplay.actions.Fire.bindings]]
path = "Gamepad/South"
[maps.Menu.actions.Submit]
type = "Button"
[[maps.Menu.actions.Submit.bindings]]
path = "Gamepad/South"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&asset).unwrap();
    input.set_provider(Box::new(MockProvider::with_devices(user_test_devices())));
    input
}

fn user_test_devices() -> Vec<InputDeviceDescription> {
    [10, 11, 20, 21]
        .into_iter()
        .map(|id| InputDeviceDescription {
            id: InputDeviceId(id),
            layout: "Gamepad".into(),
            name: "Test pad".into(),
            platform_user: None,
            controls: Vec::new(),
        })
        .collect()
}

fn users_poll(input: &mut InputState, events: &[(u32, &str, InputValue)]) {
    let mut provider = MockProvider::with_devices(user_test_devices());
    for (device, path, value) in events {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(*device),
            control_path: (*path).to_owned().into(),
            value: value.clone(),
        });
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
}

#[test]
fn two_users_with_two_pads_each_read_only_their_own_pad() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    for device in [10, 11] {
        input.pair(first, InputDeviceId(device)).unwrap();
    }
    for device in [20, 21] {
        input.pair(second, InputDeviceId(device)).unwrap();
    }
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/LeftStickX", InputValue::Axis(0.25)),
            (11, "Gamepad/LeftStickY", InputValue::Axis(0.75)),
            (20, "Gamepad/LeftStickX", InputValue::Axis(-0.5)),
            (21, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    assert_eq!(
        input
            .user(first)
            .unwrap()
            .intent_log
            .current_value(movement),
        InputValue::Vector2(Vector2::new(0.0, 0.75))
    );
    assert_eq!(
        input
            .user(second)
            .unwrap()
            .intent_log
            .current_value(movement),
        InputValue::Vector2(Vector2::new(-0.5, 0.0))
    );
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));
    assert!(input.user(second).unwrap().intent_log.is_pressed(fire));
    assert!(!input
        .user(input.primary_user())
        .unwrap()
        .intent_log
        .is_pressed(fire));
    assert!(input
        .user(first)
        .unwrap()
        .intent_log
        .read_history(fire, input.time, 1.0)
        .is_empty());
}

#[test]
fn primary_reads_unowned_devices_until_its_first_explicit_pair() {
    let mut input = users_fixture();
    let primary = input.primary_user();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    users_poll(
        &mut input,
        &[(11, "Gamepad/South", InputValue::Button(true))],
    );
    assert!(input.user(primary).unwrap().intent_log.is_pressed(fire));
    input.pair(primary, InputDeviceId(10)).unwrap();
    users_poll(&mut input, &[]);
    assert!(!input.user(primary).unwrap().intent_log.is_pressed(fire));
    input.unpair(primary, InputDeviceId(10)).unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    assert!(!input.user(primary).unwrap().intent_log.is_pressed(fire));
}

#[test]
fn removed_users_stay_invalid_and_indices_are_not_reused() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    assert!(input.user(crate::InputUser::default()).is_err());
    assert_eq!(
        input.remove_user(input.primary_user()),
        Err(crate::InputUserError::PrimaryRemoval)
    );
    input.pair(first, InputDeviceId(10)).unwrap();
    input.remove_user(first).unwrap();
    assert!(input.user(first).is_err());
    assert!(input.user_at(first.index().unwrap()).is_none());
    let third = input.add_user().unwrap();
    assert!(third.index() > second.index());
    assert_eq!(
        input.users().collect::<Vec<_>>(),
        vec![input.primary_user(), second, third]
    );
    assert_eq!(
        input.pair(first, InputDeviceId(10)),
        Err(crate::InputUserError::InvalidUser)
    );
    assert_eq!(
        input.pair(third, InputDeviceId(99)),
        Err(crate::InputUserError::DisconnectedDevice)
    );
    assert!(input.user(third).unwrap().paired_devices().next().is_none());
}

#[test]
fn contexts_and_phase_queues_belong_to_one_user() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(20)).unwrap();
    input
        .user_mut(first)
        .unwrap()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            map: "Menu".into(),
            priority: 5,
            blocking: crate::InputBlocking::All,
        })
        .unwrap();
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (20, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let submit = input.action_maps.maps["Menu"].actions["Submit"].action_id;
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));
    assert!(input.user(first).unwrap().intent_log.is_pressed(submit));
    assert!(input.user(second).unwrap().intent_log.is_pressed(fire));
    assert!(!input.user(second).unwrap().intent_log.is_pressed(submit));
    assert!(input
        .user(first)
        .unwrap()
        .pending_action_events
        .iter()
        .all(|event| event.action_id == submit));
    assert!(input
        .user(second)
        .unwrap()
        .pending_action_events
        .iter()
        .all(|event| event.action_id == fire));
}

#[test]
fn injecting_one_user_does_not_skip_provider_poll_or_the_other_user() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(20)).unwrap();
    input
        .inject_frame_input(
            first,
            FrameInput {
                delta_actions: Vec::new(),
                frame: 1,
                timestamp: 0.125,
                actions: vec![],
                actuated: vec![],
            },
        )
        .unwrap();
    users_poll(
        &mut input,
        &[(20, "Gamepad/South", InputValue::Button(true))],
    );
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    assert_eq!(input.frame, 1);
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));
    assert!(input.user(second).unwrap().intent_log.is_pressed(fire));
    assert_eq!(input.user(first).unwrap().snapshot_history.len(), 1);
    assert_eq!(input.user(second).unwrap().snapshot_history.len(), 1);
}

#[test]
fn taking_a_device_from_a_user_cancels_its_retained_toggle() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    input
        .user_mut(first)
        .unwrap()
        .accessibility
        .set_mode(fire, crate::AccessibilityMode::Toggle);
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(false))],
    );
    assert!(input.user(first).unwrap().intent_log.is_pressed(fire));
    input.pair(second, InputDeviceId(10)).unwrap();
    users_poll(&mut input, &[]);
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));
    assert!(input.user(first).unwrap().paired_devices().next().is_none());
    assert_eq!(
        input
            .user(first)
            .unwrap()
            .pending_action_events
            .iter()
            .map(|event| event.phase)
            .collect::<Vec<_>>(),
        vec![ActionPhase::Canceled]
    );
    assert!(!input.user(second).unwrap().intent_log.is_pressed(fire));
}

#[test]
fn virtual_pointer_does_not_reset_another_users_mouse_delta() {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Look]
type = "Vector2"
[[maps.Gameplay.actions.Look.bindings]]
path = "Mouse/Delta"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&asset).unwrap();
    let mut provider = MockProvider::with_devices(vec![InputDeviceDescription {
        id: InputDeviceId(30),
        layout: "Mouse".into(),
        name: "Test pointer".into(),
        platform_user: None,
        controls: Vec::new(),
    }]);
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(30),
        control_path: "Mouse/Delta".into(),
        value: InputValue::Vector2(Vector2::new(3.0, 4.0)),
    });
    input.set_provider(Box::new(provider));
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(30)).unwrap();
    input.poll_tick(0.125).unwrap();
    input.drive_pointer::<&str>([2.0, 1.0], &[]);
    input.resolve_current_raw_state(0.125);
    let look = input.action_maps.maps["Gameplay"].actions["Look"].action_id;
    assert_eq!(
        input.user(user).unwrap().intent_log.current_value(look),
        InputValue::Vector2(Vector2::new(3.0, 4.0))
    );
    assert_eq!(
        input
            .user(input.primary_user())
            .unwrap()
            .intent_log
            .current_value(look),
        InputValue::Vector2(Vector2::new(2.0, 1.0))
    );
}

#[test]
fn settings_reload_keeps_each_users_contexts_pairings_and_overrides() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let context = input
        .user_mut(user)
        .unwrap()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            map: "Menu".into(),
            priority: 5,
            blocking: crate::InputBlocking::All,
        })
        .unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(user, fire, "", 0, crate::InputCompositePart::None)
        .unwrap();
    input.override_binding(&slot, "Gamepad/East").unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    input
        .reload_config(&crate::config::InputConfig::from_toml("[input]").unwrap())
        .unwrap();
    let state = input.user(user).unwrap();
    assert_eq!(
        state
            .context_stack
            .iter()
            .map(|entry| entry.id)
            .collect::<Vec<_>>(),
        vec![context.id]
    );
    assert_eq!(
        state.paired_devices().collect::<Vec<_>>(),
        vec![InputDeviceId(10)]
    );
    assert_eq!(input.binding_path(&slot).unwrap(), "Gamepad/East");
    assert!(state.snapshot_history.is_empty());
    assert!(state.pending_action_events.is_empty());
    assert!(!state.rebind.is_active());
}

#[test]
fn play_exit_clears_user_state_without_reusing_handles() {
    let mut input = users_fixture();
    let primary = input.primary_user();
    let joined = input.add_user().unwrap();
    input.pair(primary, InputDeviceId(10)).unwrap();
    input.pair(joined, InputDeviceId(20)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let slot = input.binding_slot(primary, fire, "", 0, crate::InputCompositePart::None).unwrap();
    input.override_binding(&slot, "Gamepad/East").unwrap();
    let rebind = input.start_rebind(&slot, Default::default()).unwrap();
    let reader = input.allocate_fixed_reader(primary, map, None).unwrap();
    let context = input.primary_mut().context_stack.push(crate::InputContextDescriptor {
        name: "Menu".into(), map: "Menu".into(), priority: 5, blocking: crate::InputBlocking::All,
    }).unwrap();

    input.end_play();
    assert_eq!(input.users().collect::<Vec<_>>(), vec![primary]);
    assert!(input.user(joined).is_err());
    assert!(input.primary().paired_devices().next().is_none());
    assert!(input.primary().context_stack.is_empty());
    assert!(!input.primary().rebind.is_active());
    assert_eq!(input.binding_path(&slot).unwrap(), "Gamepad/South");
    assert!(input.rebind_status(rebind).is_none());
    assert!(input.prepare_fixed_frame(reader, 0).is_err());
    assert!(input.add_user().unwrap().index() > joined.index());
    assert_ne!(input.start_rebind(&slot, Default::default()).unwrap(), rebind);
    assert_ne!(input.allocate_fixed_reader(primary, map, None).unwrap(), reader);
    let fresh = input.primary_mut().context_stack.push(context.descriptor).unwrap();
    assert_ne!(fresh.id, context.id);
}
