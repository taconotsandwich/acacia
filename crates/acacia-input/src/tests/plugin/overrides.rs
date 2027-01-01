#[allow(clippy::too_many_arguments)]
fn install_u4_override(
    input: &mut InputState,
    user: crate::InputUser,
    action: ActionId,
    scheme: &str,
    index: u32,
    binding_id: Option<&str>,
    part: &str,
    path: &str,
) {
    let part = match part {
        "" => crate::InputCompositePart::None,
        "Up" => crate::InputCompositePart::Up,
        _ => unreachable!("fixture only overrides the main or up part"),
    };
    let slot = input
        .binding_slot(user, action, scheme, index, part)
        .unwrap();
    if let Some(binding_id) = binding_id {
        assert_eq!(
            crate::rebind::slots::find_binding(&input.action_maps, &slot.key)
                .unwrap()
                .id
                .as_deref(),
            Some(binding_id)
        );
    }
    input.override_binding(&slot, path).unwrap();
}

fn u4_resource(source: &str) -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(source).unwrap();
    crate::tests::resource_from_asset(&config).unwrap()
}

#[test]
fn overriding_the_up_part_keeps_the_other_directions() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
composite = "Directions"
parts = { up="Keyboard/KeyW", down="Keyboard/KeyS", left="Keyboard/KeyA", right="Keyboard/KeyD" }
"#,
    );
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let primary = input.primary_user();
    install_u4_override(&mut input, primary, action, "", 0, None, "Up", "Keyboard/KeyI");
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/KeyI", InputValue::Button(true)),
            make_event("Keyboard/KeyD", InputValue::Button(true)),
        ],
    );
    let Vector2 { x, y } = input.primary().intent_log.current_value(action).vector2();
    assert!((x - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.0001);
    assert!((y - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.0001);
    assert!(
        matches!(&input.action_maps.maps["Gameplay"].bindings[&action][0].source,
        crate::mapping::BindingSource::Composite(crate::mapping::CompositeBinding::Directions { up, right, .. })
        if up == "Keyboard/KeyW" && right == "Keyboard/KeyD")
    );
}

#[test]
fn binding_id_keeps_its_override_when_bindings_are_reordered() {
    let asset = |bindings: &str| {
        format!(
            r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Move]
type = "Axis"
{bindings}
"#
        )
    };
    let primary_binding = r#"
[[maps.Gameplay.actions.Move.bindings]]
id = "primary"
path = "Gamepad/LeftStickX"
"#;
    let other_binding = r#"
[[maps.Gameplay.actions.Move.bindings]]
id = "secondary"
path = "Gamepad/RightStickX"
"#;
    let mut input = u4_resource(&asset(&format!("{primary_binding}{other_binding}")));
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let primary = input.primary_user();
    install_u4_override(
        &mut input,
        primary,
        action,
        "",
        0,
        Some("primary"),
        "",
        "Gamepad/RightStickY",
    );
    let reordered = crate::config::InputConfig::from_asset_toml(&asset(&format!(
        "{other_binding}{primary_binding}"
    )))
    .unwrap();
    let prepared = input.prepare_asset_maps("fixture", &reordered).unwrap();
    input.apply_prepared_asset_maps(prepared);
    poll_button_events(
        &mut input,
        vec![make_event("Gamepad/RightStickY", InputValue::Axis(0.75))],
    );
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Axis(0.75)
    );
}

#[test]
fn one_users_override_does_not_change_another_users_authored_binding() {
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(20)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    install_u4_override(&mut input, first, fire, "", 0, None, "", "Gamepad/East");
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (20, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    assert!(!input.user(first).unwrap().intent_log.is_pressed(fire));
    assert!(input.user(second).unwrap().intent_log.is_pressed(fire));
    users_poll(&mut input, &[(10, "Gamepad/East", InputValue::Button(true))]);
    assert!(input.user(first).unwrap().intent_log.is_pressed(fire));
    assert!(input.user(second).unwrap().intent_log.is_pressed(fire));
}

#[test]
fn context_masks_follow_the_users_effective_binding_paths() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Enter"
[maps.Menu.actions.Submit]
type = "Button"
[[maps.Menu.actions.Submit.bindings]]
path = "Keyboard/Space"
"#,
    );
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let submit = input.action_maps.maps["Menu"].actions["Submit"].action_id;
    let primary = input.primary_user();
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            map: "Menu".into(),
            priority: 10,
            blocking: crate::InputBlocking::BoundControls,
        })
        .unwrap();
    install_u4_override(
        &mut input,
        primary,
        submit,
        "",
        0,
        None,
        "",
        "Keyboard/Enter",
    );
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Enter", InputValue::Button(true))],
    );
    assert!(input.primary().intent_log.is_pressed(submit));
    assert!(!input.primary().intent_log.is_pressed(jump));
}

#[test]
fn binding_ids_follow_the_rule_and_are_unique_per_action_and_scheme() {
    for invalid in ["", "0primary", "a@b", "a#b", "a.b"] {
        let source = format!(
            r#"
[maps.Gameplay.actions.Fire]
type="Button"
[[maps.Gameplay.actions.Fire.bindings]]
id={invalid:?}
path="Keyboard/Space"
"#
        );
        let config = crate::config::InputConfig::from_asset_toml(&source).unwrap();
        assert!(
            config.build(&mut ControlPathInterner::new()).is_err(),
            "invalid binding id {invalid:?}"
        );
    }
    let duplicated = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Fire]
type="Button"
[[maps.Gameplay.actions.Fire.bindings]]
id="primary"
path="Keyboard/Space"
[[maps.Gameplay.actions.Fire.bindings]]
id="primary"
path="Keyboard/Enter"
"#,
    )
    .unwrap();
    assert!(duplicated.build(&mut ControlPathInterner::new()).is_err());
    let valid = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Fire]
type="Button"
[[maps.Gameplay.actions.Fire.bindings]]
id="primary/slot"
scheme="KeyboardMouse"
path="Keyboard/Space"
[[maps.Gameplay.actions.Fire.bindings]]
id="primary/slot"
scheme="Gamepad"
path="Gamepad/South"
"#,
    )
    .unwrap();
    valid.build(&mut ControlPathInterner::new()).unwrap();
}
