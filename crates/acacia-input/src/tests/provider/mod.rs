use crate::config::InputConfig;
use crate::control_path::{ControlId, ControlPathInterner, InputDeviceId};
use crate::provider::*;
use crate::provider_conformance as conformance;
use crate::types::{InputControlBindingKind, InputValue, InputValueKind, custom_value_type_id};
use acacia_core::Vector2;

#[test]
fn null_provider_poll_returns_empty() {
    let mut provider = NullProvider;
    let mut events: Vec<RawInputEvent> = Vec::new();
    let mut text_events = Vec::new();
    provider.poll(&mut events, &mut text_events, &mut ControlPathInterner::new());
    assert!(events.is_empty());
    assert!(text_events.is_empty());
}

#[test]
fn null_provider_devices_returns_empty() {
    let provider = NullProvider;
    assert!(provider.devices().is_empty());
}

#[test]
fn mock_provider_enqueue_and_poll_drains() {
    let mut provider = MockProvider::new();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/Space".into(),
        value: InputValue::Bool(true),
    });
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/Enter".into(),
        value: InputValue::Bool(false),
    });

    let mut events: Vec<RawInputEvent> = Vec::new();
    let mut text_events = Vec::new();
    let mut controls = ControlPathInterner::new();
    provider.poll(&mut events, &mut text_events, &mut controls);
    assert_eq!(events.len(), 2);
    assert_eq!(controls.resolve(events[0].control.0), Some("Keyboard/Space"));
    assert_eq!(controls.resolve(events[1].control.0), Some("Keyboard/Enter"));

    let mut second_drain: Vec<RawInputEvent> = Vec::new();
    provider.poll(&mut second_drain, &mut text_events, &mut controls);
    assert!(second_drain.is_empty());
}

#[test]
fn mock_provider_poll_appends_to_existing_vec() {
    let mut provider = MockProvider::new();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/Space".into(),
        value: InputValue::Bool(true),
    });

    let mut controls = ControlPathInterner::new();
    let mut events: Vec<RawInputEvent> = vec![RawInputEvent {
        device_id: InputDeviceId(1),
        control: ControlId(controls.intern("Mouse/LeftButton")),
        value: InputValue::Bool(false),
    }];
    let mut text_events = Vec::new();
    provider.poll(&mut events, &mut text_events, &mut controls);
    assert_eq!(events.len(), 2);
}

#[test]
fn mock_provider_with_keyboard_and_mouse_has_two_devices() {
    let provider = MockProvider::with_keyboard_and_mouse();
    let devices = provider.devices();
    assert_eq!(devices.len(), 2);
}

#[test]
fn mock_provider_with_keyboard_and_mouse_keyboard_device() {
    let provider = MockProvider::with_keyboard_and_mouse();
    let keyboard = &provider.devices()[0];
    assert_eq!(keyboard.id, InputDeviceId(0));
    assert_eq!(keyboard.layout, "Keyboard");
    assert!(!keyboard.controls.is_empty());
}

#[test]
fn mock_provider_with_keyboard_and_mouse_mouse_device() {
    let provider = MockProvider::with_keyboard_and_mouse();
    let mouse = &provider.devices()[1];
    assert_eq!(mouse.id, InputDeviceId(1));
    assert_eq!(mouse.layout, "Mouse");
    assert!(!mouse.controls.is_empty());
}

#[test]
fn mock_provider_haptics_are_noops() {
    let mut provider = MockProvider::new();
    provider.set_haptics(InputDeviceId(0), 0.5, 0.8, 1.0);
    provider.stop_haptics(InputDeviceId(0));
}

struct ChangingDeviceProvider {
    devices: Vec<InputDeviceDescription>,
    changed: bool,
}

impl ChangingDeviceProvider {
    fn new() -> Self {
        Self {
            devices: vec![InputDeviceDescription {
                id: InputDeviceId(10),
                layout: "Keyboard".into(),
                name: "Keyboard".to_string(),
                platform_user: None,
                controls: vec![ControlInfo::new("Space", InputControlBindingKind::Button)],
            }],
            changed: false,
        }
    }
}

impl InputProvider for ChangingDeviceProvider {
    fn poll(
        &mut self,
        _events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<crate::raw::TextInputEvent>,
        _controls: &mut ControlPathInterner,
    ) {
        if self.changed {
            return;
        }
        self.changed = true;
        self.devices.push(InputDeviceDescription {
            id: InputDeviceId(11),
            layout: "Mouse".into(),
            name: "Mouse".to_string(),
            platform_user: None,
            controls: vec![ControlInfo::new("LeftButton", InputControlBindingKind::Button)],
        });
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}
}

#[test]
fn registry_refreshes_when_provider_descriptors_change() {
    let mut registry = InputProviderRegistry::new();
    registry.add(Box::new(ChangingDeviceProvider::new()));
    assert_eq!(registry.devices().len(), 1);

    let mut events = Vec::new();
    let mut text_events = Vec::new();
    registry.poll(&mut events, &mut text_events, &mut ControlPathInterner::new());

    assert_eq!(registry.devices().len(), 2);
    assert_eq!(registry.devices()[1].layout, "Mouse");
}

#[test]
fn mock_provider_conforms_to_descriptor_contract() {
    conformance::assert_provider_descriptors(
        &MockProvider::with_keyboard_and_mouse(),
        &[
            conformance::ExpectedDevice {
                id: InputDeviceId(0),
                layout: "Keyboard",
                controls: vec![
                    conformance::ExpectedControl::new("Space", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("Enter", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("Escape", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("KeyW", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("KeyA", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("KeyS", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("KeyD", InputControlBindingKind::Button),
                ],
            },
            conformance::ExpectedDevice {
                id: InputDeviceId(1),
                layout: "Mouse",
                controls: vec![
                    conformance::ExpectedControl::new("LeftButton", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("RightButton", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("MiddleButton", InputControlBindingKind::Button),
                    conformance::ExpectedControl::new("Delta", InputControlBindingKind::Vector2),
                    conformance::ExpectedControl::new("ScrollDelta", InputControlBindingKind::Vector2),
                ],
            },
        ],
        &[conformance::ExpectedScheme {
            name: "KeyboardMouse",
            devices: vec!["Keyboard", "Mouse"],
        }],
    );
}

#[test]
fn mock_provider_polled_events_match_declared_controls() {
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/Space".into(),
        value: InputValue::Bool(true),
    });
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(1),
        control_path: "Mouse/Delta".into(),
        value: InputValue::Vector2(Vector2::new(2.0, -1.0)),
    });
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(1),
        control_path: "Mouse/ScrollDelta".into(),
        value: InputValue::Vector2(Vector2::new(0.0, 1.0)),
    });

    let devices = provider.devices().to_vec();
    let mut events = Vec::new();
    let mut text_events = Vec::new();
    let mut controls = ControlPathInterner::new();
    provider.poll(&mut events, &mut text_events, &mut controls);

    conformance::assert_events_match_descriptors(&devices, &events, &controls, None);
}

#[test]
fn custom_provider_event_conformance_checks_schema_hash_and_size() {
    let config = InputConfig::from_toml(
        r#"
[input.valueTypes.HandJoint]
fields = [
  { name = "Tracked", type = "Button" },
  { name = "Pressure", type = "Axis" },
]
actuation = { field = "Tracked", equals = true }
"#,
    )
    .unwrap();
    let mut interner = ControlPathInterner::new();
    let (action_maps, _, _) = config.build(&mut interner).unwrap();
    let type_id = custom_value_type_id("HandJoint");
    let schema_hash = action_maps.custom_value_schema_hash(type_id);
    let devices = vec![InputDeviceDescription {
        id: InputDeviceId(7),
        layout: "XRController".into(),
        name: "XR Left".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::typed(
            "Left/Joint",
            InputControlBindingKind::None,
            InputValueKind::Custom("HandJoint".to_string()),
        )],
    }];
    let provider = MockProvider::with_devices(devices.clone());
    conformance::assert_provider_descriptors(
        &provider,
        &[conformance::ExpectedDevice {
            id: InputDeviceId(7),
            layout: "XRController",
            controls: vec![conformance::ExpectedControl::typed(
                "Left/Joint",
                InputControlBindingKind::None,
                InputValueKind::Custom("HandJoint".to_string()),
            )],
        }],
        &[conformance::ExpectedScheme {
            name: "XR",
            devices: vec!["XRController"],
        }],
    );
    let valid = [QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "XRController/Left/Joint".into(),
        value: InputValue::custom(type_id, schema_hash, [1, 0, 0, 0, 0]),
    }
    .intern(&mut interner)];
    conformance::assert_events_match_descriptors(&devices, &valid, &interner, Some(&action_maps));

    let invalid = [QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "XRController/Left/Joint".into(),
        value: InputValue::custom(type_id, schema_hash, [1, 0, 0, 0]),
    }
    .intern(&mut interner)];
    let errors = conformance::event_errors(&devices, &invalid, &interner, Some(&action_maps));
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("does not match declared value type"));
}

#[test]
fn custom_provider_actuation_modes_are_conformance_checked() {
    let config = InputConfig::from_toml(
        r#"
[input.valueTypes.Marker]
actuation = "presence"

[input.valueTypes.Disabled]
actuation = "none"

[input.valueTypes.Tracked]
fields = [{ name = "Tracked", type = "Button" }]
actuation = { field = "Tracked", equals = true }

[input.valueTypes.Grip]
fields = [{ name = "Pressure", type = "Axis" }]
actuation = { field = "Pressure", mode = "threshold", threshold = 0.5 }

[input.valueTypes.Velocity]
fields = [{ name = "Value", type = "Vector3" }]
actuation = { field = "Value", mode = "non_default" }
"#,
    )
    .unwrap();
    let mut interner = ControlPathInterner::new();
    let (action_maps, _, _) = config.build(&mut interner).unwrap();

    let marker = action_maps.custom_value_schema(custom_value_type_id("Marker")).unwrap();
    assert!(marker.value([]).as_bool());
    assert_eq!(marker.value([]).as_f32(), 1.0);

    let disabled = action_maps
        .custom_value_schema(custom_value_type_id("Disabled"))
        .unwrap();
    assert!(!disabled.value([]).as_bool());
    assert_eq!(disabled.value([]).as_f32(), 0.0);

    let tracked = action_maps
        .custom_value_schema(custom_value_type_id("Tracked"))
        .unwrap();
    assert!(tracked.value([1]).as_bool());
    assert!(!tracked.value([0]).as_bool());

    let grip = action_maps.custom_value_schema(custom_value_type_id("Grip")).unwrap();
    assert!(!grip.value(0.49f32.to_le_bytes()).as_bool());
    assert!(grip.value(0.5f32.to_le_bytes()).as_bool());
    assert_eq!(grip.value(0.75f32.to_le_bytes()).as_f32(), 0.75);

    let velocity = action_maps
        .custom_value_schema(custom_value_type_id("Velocity"))
        .unwrap();
    let mut payload = Vec::new();
    for value in [0.0f32, 0.0, 0.0] {
        payload.extend_from_slice(&value.to_le_bytes());
    }
    assert!(!velocity.value(payload.clone()).as_bool());
    payload.clear();
    for value in [1.0f32, 0.0, 0.0] {
        payload.extend_from_slice(&value.to_le_bytes());
    }
    assert!(velocity.value(payload).as_bool());
}

#[test]
fn descriptor_conformance_reports_duplicate_controls_deterministically() {
    let devices = vec![InputDeviceDescription {
        id: InputDeviceId(3),
        layout: "Keyboard".into(),
        name: "Keyboard".to_string(),
        platform_user: None,
        controls: vec![
            ControlInfo::new("Space", InputControlBindingKind::Button),
            ControlInfo::new("Space", InputControlBindingKind::Button),
        ],
    }];

    let errors = conformance::descriptor_errors(&devices, &[], &[]);
    assert_eq!(
        errors,
        vec!["duplicate control path for device 3: Keyboard/Space".to_string()]
    );
}

#[test]
fn descriptor_conformance_reports_invalid_paths_and_missing_scheme_devices() {
    let devices = vec![InputDeviceDescription {
        id: InputDeviceId(4),
        layout: "".into(),
        name: "Broken".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::new("Left//Trigger", InputControlBindingKind::Axis)],
    }];

    let errors = conformance::descriptor_errors(
        &devices,
        &[],
        &[conformance::ExpectedScheme {
            name: "XR",
            devices: vec!["XRController"],
        }],
    );

    assert_eq!(
        errors,
        vec![
            "invalid layout name for device 4: ''".to_string(),
            "invalid control name for device 4: 'Left//Trigger'".to_string(),
            "scheme 'XR' references layout 'XRController' that no provider device declares".to_string(),
        ]
    );
}

#[test]
fn event_conformance_reports_undeclared_controls_and_wrong_value_kinds() {
    let devices = vec![InputDeviceDescription {
        id: InputDeviceId(1),
        layout: "Mouse".into(),
        name: "Mouse".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::new("Delta", InputControlBindingKind::Vector2)],
    }];
    let mut controls = ControlPathInterner::new();
    let events: Vec<RawInputEvent> = [
        QueuedInputEvent {
            device_id: InputDeviceId(1),
            control_path: "Mouse/Delta".into(),
            value: InputValue::Axis(1.0),
        },
        QueuedInputEvent {
            device_id: InputDeviceId(1),
            control_path: "Mouse/Wheel".into(),
            value: InputValue::Vector2(Vector2::new(0.0, 1.0)),
        },
    ]
    .into_iter()
    .map(|event| event.intern(&mut controls))
    .collect();

    let errors = conformance::event_errors(&devices, &events, &controls, None);
    assert_eq!(
        errors,
        vec![
            "event path 'Mouse/Delta' value Axis(1.0) does not match declared value type Vector2".to_string(),
            "event path 'Mouse/Wheel' references undeclared control".to_string(),
        ]
    );
}
