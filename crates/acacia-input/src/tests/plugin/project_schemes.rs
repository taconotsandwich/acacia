fn project_scheme_devices(layouts: &[&'static str]) -> Vec<crate::provider::InputDeviceDescription> {
    layouts
        .iter()
        .enumerate()
        .map(|(index, layout)| crate::provider::InputDeviceDescription {
            id: InputDeviceId(index as u32),
            layout: (*layout).into(),
            name: layout.to_string(),
            platform_user: None,
            controls: vec![],
        })
        .collect()
}

#[test]
fn project_default_is_reevaluated_until_the_first_device_press() {
    let mut input = scheme_resource();
    input.set_provider(Box::new(crate::provider::MockProvider::with_devices(
        project_scheme_devices(&["Gamepad"]),
    )));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
    input.set_provider(Box::new(crate::provider::MockProvider::with_devices(
        project_scheme_devices(&["Gamepad", "Keyboard", "Mouse"]),
    )));
    input.poll_tick(0.125).unwrap();
    assert_eq!(
        input.primary().active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
    let mut provider = crate::provider::MockProvider::with_devices(project_scheme_devices(&[
        "Gamepad", "Keyboard", "Mouse",
    ]));
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Gamepad/South".into(),
        value: InputValue::Bool(true),
    });
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
}

#[test]
fn touch_began_selects_the_declared_touch_scheme() {
    let mut input = scheme_resource();
    input.poll_tick(0.125).unwrap();
    assert_eq!(
        input.primary().active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
    let mut provider = crate::provider::MockProvider::with_devices(project_scheme_devices(&[
        "Keyboard",
        "Mouse",
        "TouchScreen",
    ]));
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(2),
        control_path: "TouchScreen/Finger0/Phase".into(),
        value: InputValue::Axis(1.0),
    });
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Touch"));
}

#[test]
fn analog_input_can_select_the_last_used_device_after_a_press() {
    let mut input = scheme_resource();
    input
        .set_scheme(input.primary_user(), "KeyboardMouse")
        .unwrap();
    let mut provider = crate::provider::MockProvider::with_devices(project_scheme_devices(&[
        "Gamepad", "Keyboard", "Mouse",
    ]));
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Gamepad/LeftStickX".into(),
        value: InputValue::Axis(0.75),
    });
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
}

/// Project schemes in the pick order Gamepad, KeyboardMouse (the default)
/// and Touch, and two layouts that extend required ones: DualSense extends
/// Gamepad and Trackpad extends Mouse.
fn pick_order_resource() -> InputResource {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.schemes.Gamepad]
requires = ["Gamepad"]
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
[input.schemes.Touch]
requires = ["TouchScreen"]
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input
        .add_layouts([("DualSense", "Gamepad"), ("Trackpad", "Mouse")].map(|(name, base)| {
            crate::layout::LayoutFile {
                name: name.into(),
                extends: Some(base.into()),
                controls: Vec::new(),
            }
        }))
        .unwrap();
    input
}

/// Connects `devices`, each an id and a layout, presses each of `presses`,
/// a device id and a button path, and polls.
fn pick_poll(
    input: &mut InputResource,
    devices: &[(u32, &'static str)],
    presses: &[(u32, &'static str)],
) {
    let mut provider = crate::provider::MockProvider::with_devices(
        devices
            .iter()
            .map(|(id, layout)| crate::provider::InputDeviceDescription {
                id: InputDeviceId(*id),
                layout: (*layout).into(),
                name: layout.to_string(),
                platform_user: None,
                controls: vec![],
            })
            .collect(),
    );
    for (device, path) in presses {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(*device),
            control_path: (*path).into(),
            value: InputValue::Bool(true),
        });
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
}

fn user_scheme(input: &InputResource, user: crate::InputUser) -> Option<&str> {
    input.user(user).unwrap().active_scheme.as_deref()
}

#[test]
fn users_switch_schemes_independently() {
    let mut input = pick_order_resource();
    let devices = [
        (0, "DualSense"),
        (1, "Keyboard"),
        (2, "Trackpad"),
        (3, "DualSense"),
    ];
    pick_poll(&mut input, &devices, &[]);
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    for device in [0, 1, 2] {
        input.pair(first, InputDeviceId(device)).unwrap();
    }
    input.pair(second, InputDeviceId(3)).unwrap();

    pick_poll(&mut input, &devices, &[]);
    assert_eq!(user_scheme(&input, first), Some("KeyboardMouse"));
    assert_eq!(user_scheme(&input, second), Some("Gamepad"));

    pick_poll(&mut input, &devices, &[(0, "Gamepad/South")]);
    assert_eq!(user_scheme(&input, first), Some("Gamepad"));
    pick_poll(&mut input, &devices, &[(1, "Keyboard/Space")]);
    assert_eq!(user_scheme(&input, first), Some("KeyboardMouse"));
    assert_eq!(user_scheme(&input, second), Some("Gamepad"));
    assert_eq!(
        input.user(second).unwrap().pending_scheme_changes.len(),
        1,
        "the second user picked its scheme once"
    );
}

#[test]
fn pick_order_takes_the_default_when_its_devices_are_connected() {
    let mut input = pick_order_resource();
    let all = [(0, "DualSense"), (1, "Keyboard"), (2, "Trackpad")];
    pick_poll(&mut input, &all, &[]);
    assert_eq!(
        input.primary().active_scheme.as_deref(),
        Some("KeyboardMouse"),
        "the default comes before the first declared scheme"
    );
    pick_poll(&mut input, &all[..2], &[]);
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
    pick_poll(&mut input, &all, &[]);
    assert_eq!(
        input.primary().active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
}

#[test]
fn pick_order_falls_to_the_first_connected_scheme_when_the_current_one_loses_its_devices() {
    let mut input = pick_order_resource();
    pick_poll(
        &mut input,
        &[(0, "Keyboard"), (1, "TouchScreen"), (2, "DualSense")],
        &[(2, "Gamepad/South")],
    );
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
    pick_poll(&mut input, &[(0, "Keyboard"), (1, "TouchScreen")], &[]);
    assert_eq!(
        input.primary().active_scheme.as_deref(),
        Some("Touch"),
        "the default KeyboardMouse has no mouse"
    );
}

#[test]
fn rebinding_a_scheme_slot_takes_a_device_whose_layout_extends_the_required_one() {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Fire]
type = "Button"
[[maps.Gameplay.actions.Fire.bindings]]
scheme = "Gamepad"
path = "Gamepad/South"
"#,
    )
    .unwrap();
    let mut input = pick_order_resource();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    pick_poll(&mut input, &[(0, "DualSense")], &[]);
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let slot = input
        .binding_slot(
            input.primary_user(),
            fire,
            "Gamepad",
            0,
            crate::InputCompositePart::None,
        )
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    pick_poll(&mut input, &[(0, "DualSense")], &[(0, "Gamepad/East")]);
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Completed {
            path: "Gamepad/East".into()
        })
    );
}
