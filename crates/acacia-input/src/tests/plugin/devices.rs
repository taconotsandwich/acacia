fn fixture_device_id(path: &str) -> InputDeviceId {
    match path.split('/').next().unwrap() {
        "Keyboard" => InputDeviceId(0),
        "Mouse" => InputDeviceId(1),
        "XRController" => InputDeviceId(7),
        "Gamepad" => InputDeviceId(11),
        "TouchScreen" => InputDeviceId(12),
        "VRController" => InputDeviceId(13),
        "VR" => InputDeviceId(14),
        _ => panic!("test layout requires an explicit fixture device"),
    }
}

fn make_event(path: &str, value: InputValue) -> QueuedInputEvent {
    QueuedInputEvent {
        device_id: fixture_device_id(path),
        control_path: path.to_owned().into(),
        value,
    }
}

fn test_input_devices() -> Vec<InputDeviceDescription> {
    let mut devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
    for (id, layout) in [
        (7, "XRController"),
        (11, "Gamepad"),
        (12, "TouchScreen"),
        (13, "VRController"),
        (14, "VR"),
    ] {
        devices.push(InputDeviceDescription {
            id: InputDeviceId(id),
            layout: layout.into(),
            name: layout.into(),
            platform_user: None,
            controls: Vec::new(),
        });
    }
    devices
}

fn custom_fixture_provider() -> MockProvider {
    MockProvider::with_devices(vec![InputDeviceDescription {
        id: InputDeviceId(7),
        layout: "XRController".into(),
        name: "Test custom input".into(),
        platform_user: None,
        controls: Vec::new(),
    }])
}

#[test]
fn process_raw_event_routes_gamepad_button() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(&make_event("Gamepad/South", InputValue::Bool(true)).intern(&mut interner), &mut raw, &interner);

    assert_eq!(raw.gamepads.len(), 1);
    let id = interner.lookup("Gamepad/South").unwrap();
    assert!(raw.gamepads[0].is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_gamepad_axis() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(&make_event("Gamepad/LeftStickX", InputValue::Axis(0.75)).intern(&mut interner), &mut raw, &interner);

    assert_eq!(raw.gamepads.len(), 1);
    let id = interner.lookup("Gamepad/LeftStickX").unwrap();
    let axis_val = raw.gamepads[0]
        .axes
        .get(&crate::control_path::ControlId(id))
        .copied()
        .unwrap_or(0.0);
    assert!((axis_val - 0.75).abs() < 1e-6);
}

#[test]
fn process_raw_event_stores_custom_provider_value() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(&make_event("VR/TriggerLeft", InputValue::Axis(0.5)).intern(&mut interner), &mut raw, &interner);

    assert!(raw.gamepads.is_empty());
    let id = interner.lookup("VR/TriggerLeft").unwrap();
    assert_eq!(
        raw.generic(crate::control_path::ControlId(id)),
        Some(InputValue::Axis(0.5))
    );
}

struct NamedGamepadProvider(crate::provider::MockProvider);

impl InputProvider for NamedGamepadProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text: &mut Vec<crate::raw::TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        self.0.poll(events, text, controls);
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        self.0.devices()
    }

    fn gamepad_model(&self, _device_id: InputDeviceId) -> crate::types::GamepadModel {
        crate::types::GamepadModel::PlayStation
    }

    fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: InputDeviceId) {}
}

fn named_gamepad_provider() -> NamedGamepadProvider {
    named_pad_provider("Gamepad")
}

fn named_pad_provider(layout: &'static str) -> NamedGamepadProvider {
    NamedGamepadProvider(MockProvider::with_devices(vec![InputDeviceDescription {
        id: InputDeviceId(100),
        layout: layout.into(),
        name: "Test pad".to_string(),
        platform_user: None,
        controls: Vec::new(),
    }]))
}

#[test]
fn gamepad_state_uses_the_connected_device_info() {
    let mut provider = named_gamepad_provider();
    provider.0.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(100),
        control_path: "Gamepad/South".into(),
        value: InputValue::Bool(true),
    });
    let mut input = InputState::new();
    input.set_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).unwrap();

    let pad = &input.raw_state.gamepads[0];
    assert_eq!(pad.name, "Test pad");
    assert_eq!(pad.model, crate::types::GamepadModel::PlayStation);
    assert!(pad.connected);
    input.poll_tick(1.0 / 60.0).unwrap();
    assert_eq!(input.raw_state.gamepads.len(), 1);
}

#[test]
fn a_connected_gamepad_has_metadata_before_its_first_input() {
    let mut input = InputState::new();
    input.set_provider(Box::new(named_gamepad_provider()));
    input.poll_tick(1.0 / 60.0).unwrap();
    let pad = &input.raw_state.gamepads[0];
    assert_eq!(pad.name, "Test pad");
    assert_eq!(pad.model, crate::types::GamepadModel::PlayStation);
}

#[test]
fn gamepad_path_binds_a_device_whose_layout_extends_gamepad() {
    let asset = crate::config::InputConfig::from_asset_toml(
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
    let mut input = crate::tests::resource_from_asset(&asset).unwrap();
    input
        .add_layouts([crate::layout::LayoutFile {
            name: "DualSense".into(),
            extends: Some("Gamepad".into()),
            controls: Vec::new(),
        }])
        .unwrap();
    input.set_provider(Box::new(named_pad_provider("DualSense")));
    input.poll_tick(1.0 / 60.0).unwrap();
    let pad = &input.raw_state.gamepads[0];
    assert_eq!(pad.name, "Test pad");
    assert_eq!(pad.model, crate::types::GamepadModel::PlayStation);

    let mut provider = named_pad_provider("DualSense");
    provider.0.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(100),
        control_path: "Gamepad/South".into(),
        value: InputValue::Bool(true),
    });
    input.set_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).unwrap();

    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    assert!(input.primary().intent_log.is_pressed(fire));
    assert_eq!(input.raw_state.gamepads.len(), 1);
}

#[test]
fn unplugged_pad_releases_held_buttons_and_reports_its_type() {
    let mut provider = named_gamepad_provider();
    for (path, value) in [
        ("Gamepad/South", InputValue::Bool(true)),
        ("Gamepad/LeftStickX", InputValue::Axis(0.75)),
    ] {
        provider.0.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(100),
            control_path: path.to_owned().into(),
            value,
        });
    }
    let mut input = InputState::new();
    input.set_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).unwrap();
    assert_eq!(input.pending_device_connected[0].device_id, InputDeviceId(100));
    let south = ControlId(input.interner.lookup("Gamepad/South").unwrap());
    assert!(input.raw_state.gamepads[0].is_held(south));

    let mut disconnected = MockProvider::new();
    disconnected.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(100),
        control_path: "Gamepad/South".into(),
        value: InputValue::Bool(true),
    });
    input.set_provider(Box::new(disconnected));
    input.poll_tick(1.0 / 60.0).unwrap();
    assert_eq!(input.pending_device_disconnected.len(), 1);
    let event = &input.pending_device_disconnected[0];
    assert_eq!(event.device_id, InputDeviceId(100));
    assert_eq!(event.device_type, "Gamepad");
    assert_eq!(event.device_name, "Test pad");
    let pad = &input.raw_state.gamepads[0];
    assert!(!pad.connected);
    assert!(!pad.is_held(south));
    assert!(!pad.is_down(south));
    assert!(pad.is_up(south));
    assert!(pad.axes.is_empty());

    input.poll_tick(1.0 / 60.0).unwrap();
    assert!(input.pending_device_disconnected.is_empty());
    assert!(!input.raw_state.gamepads[0].is_up(south));
    input.set_provider(Box::new(named_gamepad_provider()));
    input.poll_tick(1.0 / 60.0).unwrap();
    assert_eq!(input.raw_state.gamepads.len(), 1);
    assert!(input.raw_state.gamepads[0].connected);
    assert!(!input.raw_state.gamepads[0].is_held(south));
}

#[test]
fn touch_deltas_accumulate_and_a_reused_slot_starts_at_zero() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    for (path, value) in [
        ("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)),
        (
            "TouchScreen/Finger0/Delta",
            InputValue::Vector2([2.0, -1.0]),
        ),
        (
            "TouchScreen/Finger0/Delta",
            InputValue::Vector2([3.0, 4.0]),
        ),
    ] {
        process_raw_event(&make_event(path, value).intern(&mut interner), &mut raw, &interner);
    }
    assert_eq!(raw.touch.fingers[0].delta, [5.0, 3.0]);
    process_raw_event(&make_event("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)).intern(&mut interner), &mut raw, &interner);
    assert_eq!(raw.touch.fingers[0].delta, [0.0, 0.0]);
}

#[test]
fn raw_mouse_motion_accumulates_for_one_frame() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    for delta in [[3.0, -1.0], [2.0, 4.0]] {
        process_raw_event(&make_event("Mouse/Delta", InputValue::Vector2(delta)).intern(&mut interner), &mut raw, &interner);
    }
    assert_eq!(raw.mouse.delta, [5.0, 3.0]);
    raw.begin_frame();
    assert_eq!(raw.mouse.delta, [0.0, 0.0]);
}

#[test]
fn mouse_state_is_locked_after_the_lock_applies() {
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_resource(Input::new());
    app.add_resource(PendingInputProviders::default());
    app.add_event::<DeviceConnectedEvent>();
    app.add_event::<DeviceDisconnectedEvent>();
    app.add_event::<ControlSchemeChanged>();
    app.add_event::<InputUnpairedDeviceUse>();
    app.add_event::<crate::InputRebindFinished>();
    app.add_event::<crate::ActionEvent>();
    let mut cursor = crate::cursor::CursorState::new();
    cursor.lock_mode = acacia_core::CursorLockMode::Locked;
    cursor.visible = false;
    app.add_resource(cursor);
    app.add_system(Phase::EarlyUpdate, input_poll);
    app.update();
    {
        let input_res = app.world.resource::<Input>();
        let mouse = &InputState::of(&input_res).raw_state.mouse;
        assert!(mouse.locked);
        assert!(!mouse.visible);
    }
    {
        let cursor = app.world.resource_mut::<crate::cursor::CursorState>();
        cursor.lock_mode = acacia_core::CursorLockMode::None;
        cursor.visible = true;
    }
    app.update();
    {
        let input_res = app.world.resource::<Input>();
        let mouse = &InputState::of(&input_res).raw_state.mouse;
        assert!(!mouse.locked);
        assert!(mouse.visible);
    }
    {
        let cursor = app.world.resource_mut::<crate::cursor::CursorState>();
        cursor.lock_mode = acacia_core::CursorLockMode::Locked;
        cursor.visible = false;
        cursor.dirty = true;
    }
    app.update();
    {
        let input_res = app.world.resource::<Input>();
        let mouse = &InputState::of(&input_res).raw_state.mouse;
        assert!(!mouse.locked);
        assert!(mouse.visible);
    }
}

#[test]
fn rejected_poll_preserves_mouse_flags() {
    let mut input = InputState::new();
    input
        .primary_mut()
        .inject_frame_input(crate::snapshot::FrameInput {
            delta_actions: Vec::new(),
            frame: 1,
            timestamp: 0.0,
            actions: vec![crate::snapshot::FrameActionState {
                action_id: ActionId(0),
                phase: ActionPhase::Performed,
                value: InputValue::custom(1, 1, [1, 2, 3, 4]),
            }],
            actuated: Vec::new(),
        });
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    app.add_resource(input.into_input());
    app.add_resource(PendingInputProviders::default());
    app.add_event::<DeviceConnectedEvent>();
    app.add_event::<DeviceDisconnectedEvent>();
    app.add_event::<ControlSchemeChanged>();
    app.add_event::<InputUnpairedDeviceUse>();
    app.add_event::<crate::InputRebindFinished>();
    app.add_event::<crate::ActionEvent>();
    let mut cursor = crate::cursor::CursorState::new();
    cursor.lock_mode = acacia_core::CursorLockMode::Locked;
    cursor.visible = false;
    app.add_resource(cursor);
    app.add_system(Phase::EarlyUpdate, input_poll);
    app.update();
    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
    assert_eq!(input.frame, 0);
    assert!(!input.raw_state.mouse.locked);
    assert!(input.raw_state.mouse.visible);
}
