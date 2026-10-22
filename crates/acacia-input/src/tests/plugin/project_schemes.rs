fn project_scheme_devices(layouts: &[&'static str]) -> Vec<crate::provider::DeviceInfo> {
    layouts
        .iter()
        .enumerate()
        .map(|(index, layout)| crate::provider::DeviceInfo {
            id: DeviceId(index as u32),
            device_type: layout,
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
        device_id: DeviceId(0),
        control_path: "Gamepad/South".into(),
        value: ActionValue::Bool(true),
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
        device_id: DeviceId(2),
        control_path: "TouchScreen/Finger0/Phase".into(),
        value: ActionValue::Axis(1.0),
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
        device_id: DeviceId(0),
        control_path: "Gamepad/LeftStickX".into(),
        value: ActionValue::Axis(0.75),
    });
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().active_scheme.as_deref(), Some("Gamepad"));
}
