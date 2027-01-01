/// Two users on two pads each, with a Look stick that normalizes and a Turn
/// stick axis behind an authored dead zone.
fn processor_override_fixture() -> (InputState, crate::InputUser, crate::InputUser) {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Look]
type = "Vector2"
[[maps.Gameplay.actions.Look.bindings]]
path = "Gamepad/LeftStick"
processors = ["Normalize"]
[maps.Gameplay.actions.Turn]
type = "Axis"
[[maps.Gameplay.actions.Turn.bindings]]
path = "Gamepad/RightStickX"
processors = ["Deadzone(0.5)"]
[maps.Gameplay.actions.Fire]
type = "Button"
[[maps.Gameplay.actions.Fire.bindings]]
path = "Gamepad/South"
"#,
    );
    input.set_provider(Box::new(MockProvider::with_devices(user_test_devices())));
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(20)).unwrap();
    (input, first, second)
}

fn gameplay_action(input: &InputState, name: &str) -> ActionId {
    input.action_maps.maps["Gameplay"].actions[name].action_id
}

fn user_value(input: &InputState, user: crate::InputUser, action: ActionId) -> InputValue {
    input.user(user).unwrap().intent_log.current_value(action)
}

#[test]
fn processor_overrides_follow_the_authored_chain_for_their_user_only() {
    let (mut input, first, second) = processor_override_fixture();
    let look = gameplay_action(&input, "Look");
    let turn = gameplay_action(&input, "Turn");
    let look_overrides = crate::InputProcessorOverrides {
        scale: Vector2::new(0.5, 0.25),
        invert_x: false,
        invert_y: true,
        deadzone: None,
    };
    let turn_overrides = crate::InputProcessorOverrides {
        scale: Vector2::new(2.0, 8.0),
        invert_x: true,
        invert_y: false,
        deadzone: Some(0.25),
    };
    input.set_processor_overrides(first, look, look_overrides).unwrap();
    input.set_processor_overrides(first, turn, turn_overrides).unwrap();
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/LeftStickX", InputValue::Axis(0.0)),
            (10, "Gamepad/LeftStickY", InputValue::Axis(0.5)),
            (10, "Gamepad/RightStickX", InputValue::Axis(0.625)),
            (20, "Gamepad/LeftStickX", InputValue::Axis(0.0)),
            (20, "Gamepad/LeftStickY", InputValue::Axis(0.5)),
            (20, "Gamepad/RightStickX", InputValue::Axis(0.625)),
        ],
    );
    assert_eq!(user_value(&input, first, look), InputValue::Vector2(Vector2::new(0.0, -0.25)));
    assert_eq!(user_value(&input, first, turn), InputValue::Axis(-1.0));
    assert_eq!(user_value(&input, second, look), InputValue::Vector2(Vector2::new(0.0, 1.0)));
    assert_eq!(user_value(&input, second, turn), InputValue::Axis(0.25));
    assert_eq!(input.processor_overrides(first, look), Ok(look_overrides));
    assert_eq!(
        input.processor_overrides(second, look),
        Ok(crate::InputProcessorOverrides::default())
    );
    assert_eq!(
        input.action_maps.maps["Gameplay"].bindings[&turn][0].processors,
        [crate::processor::Processor::Deadzone(0.5)]
    );
    assert_eq!(
        input.action_maps.maps["Gameplay"].bindings[&look][0].processors,
        [crate::processor::Processor::Normalize]
    );
}

#[test]
fn default_processor_overrides_remove_them_and_reset_all_keeps_them() {
    let (mut input, first, _) = processor_override_fixture();
    let turn = gameplay_action(&input, "Turn");
    let inverted = crate::InputProcessorOverrides {
        invert_x: true,
        ..Default::default()
    };
    input.set_processor_overrides(first, turn, inverted).unwrap();
    assert_eq!(input.user(first).unwrap().binding_overrides.len(), 1);
    input.reset_all_bindings(first).unwrap();
    assert_eq!(input.processor_overrides(first, turn), Ok(inverted));
    input
        .set_processor_overrides(first, turn, crate::InputProcessorOverrides::default())
        .unwrap();
    assert!(input.user(first).unwrap().binding_overrides.is_empty());
    users_poll(&mut input, &[(10, "Gamepad/RightStickX", InputValue::Axis(0.75))]);
    assert_eq!(user_value(&input, first, turn), InputValue::Axis(0.5));
}

#[test]
fn processor_overrides_refuse_a_missing_user_or_action_and_values_off_their_range() {
    let (mut input, first, _) = processor_override_fixture();
    let turn = gameplay_action(&input, "Turn");
    let gone = crate::InputUser::from_index(9).unwrap();
    let valid = crate::InputProcessorOverrides::default();
    let user_error = Err(crate::BindingError::InvalidUser(crate::InputUserError::InvalidUser));
    assert_eq!(input.processor_overrides(gone, turn), user_error.clone().map(|()| valid));
    assert_eq!(input.set_processor_overrides(gone, turn, valid), user_error);
    assert_eq!(
        input.processor_overrides(first, ActionId(7)),
        Err(crate::BindingError::UnknownAction)
    );
    assert_eq!(
        input.set_processor_overrides(first, ActionId(7), valid),
        Err(crate::BindingError::UnknownAction)
    );
    for overrides in [
        crate::InputProcessorOverrides {
            scale: Vector2::new(0.0, 1.0),
            ..valid
        },
        crate::InputProcessorOverrides {
            deadzone: Some(1.0),
            ..valid
        },
    ] {
        assert_eq!(
            input.set_processor_overrides(first, turn, overrides),
            Err(crate::BindingError::InvalidProcessorOverrides)
        );
    }
    assert!(input.user(first).unwrap().binding_overrides.is_empty());
}

#[test]
fn processor_overrides_save_parse_and_load_with_the_binding_paths() {
    let (mut input, first, second) = processor_override_fixture();
    let look = gameplay_action(&input, "Look");
    let fire = gameplay_action(&input, "Fire");
    let overrides = crate::InputProcessorOverrides {
        scale: Vector2::new(1.5, 0.75),
        invert_x: true,
        invert_y: false,
        deadzone: Some(0.125),
    };
    input.set_processor_overrides(first, look, overrides).unwrap();
    let slot = input
        .binding_slot(first, fire, "", 0, crate::InputCompositePart::None)
        .unwrap();
    input.override_binding(&slot, "Gamepad/East").unwrap();
    let saved = input.save_binding_overrides(first).unwrap();
    assert_eq!(saved.len(), 2);
    let text = saved.to_toml();
    assert_eq!(
        text,
        "[overrides]\n\"Gameplay/Fire@#0\" = \"Gamepad/East\"\n\n[processors.\"Gameplay/Look\"]\n\
         scale = [1.5, 0.75]\ninvert_x = true\ninvert_y = false\ndeadzone = 0.125\n"
    );

    let parsed = input.parse_binding_overrides(&format!(
        "{text}\n[processors.\"Gameplay/Gone\"]\ninvert_y = true\n"
    ));
    assert_eq!(parsed.len(), 2);
    let issues: Vec<_> = parsed.issues().iter().map(|issue| issue.key.as_str()).collect();
    assert_eq!(issues, ["Gameplay/Gone"]);
    assert_eq!(input.load_binding_overrides(second, &parsed).unwrap(), parsed.issues());
    assert_eq!(input.processor_overrides(second, look), Ok(overrides));
    let second_slot = input
        .binding_slot(second, fire, "", 0, crate::InputCompositePart::None)
        .unwrap();
    assert_eq!(input.binding_path(&second_slot).unwrap(), "Gamepad/East");
}

#[test]
fn processor_overrides_of_an_action_that_reloads_away_are_dropped_with_an_issue() {
    let (mut input, first, second) = processor_override_fixture();
    let look = gameplay_action(&input, "Look");
    let inverted = crate::InputProcessorOverrides {
        invert_y: true,
        ..Default::default()
    };
    input.set_processor_overrides(first, look, inverted).unwrap();
    let saved = input.save_binding_overrides(first).unwrap();
    let reloaded = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Fire]
type = "Button"
[[maps.Gameplay.actions.Fire.bindings]]
path = "Gamepad/South"
"#,
    )
    .unwrap();
    let prepared = input.prepare_asset_maps("fixture", &reloaded).unwrap();
    input.apply_prepared_asset_maps(prepared);
    assert_eq!(input.processor_overrides(first, look), Err(crate::BindingError::UnknownAction));
    let issues = input.load_binding_overrides(second, &saved).unwrap();
    assert_eq!(
        issues,
        [crate::InputOverrideIssue {
            key: "Gameplay/Look".into(),
            reason: "action is no longer available".into(),
        }]
    );
    assert!(input.user(second).unwrap().binding_overrides.is_empty());
}
