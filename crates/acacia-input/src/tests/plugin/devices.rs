#[test]
fn process_raw_event_routes_gamepad_button() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Gamepad/South", ActionValue::Bool(true)),
        &mut raw,
        &mut interner,
    );

    assert_eq!(raw.gamepads.len(), 1);
    let id = interner.lookup("Gamepad/South").unwrap();
    assert!(raw.gamepads[0].is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_gamepad_axis() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Gamepad/LeftStickX", ActionValue::Axis(0.75)),
        &mut raw,
        &mut interner,
    );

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

    process_raw_event(
        &make_event("VR/TriggerLeft", ActionValue::Axis(0.5)),
        &mut raw,
        &mut interner,
    );

    assert!(raw.gamepads.is_empty());
    let id = interner.lookup("VR/TriggerLeft").unwrap();
    assert_eq!(
        raw.generic(crate::control_path::ControlId(id)),
        Some(ActionValue::Axis(0.5))
    );
}

struct NamedGamepadProvider(crate::provider::MockProvider);

impl InputProvider for NamedGamepadProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text: &mut Vec<crate::raw::TextInputEvent>,
    ) {
        self.0.poll(events, text);
    }

    fn devices(&self) -> &[DeviceInfo] {
        self.0.devices()
    }

    fn gamepad_model(&self, _device_id: DeviceId) -> crate::types::GamepadModel {
        crate::types::GamepadModel::PlayStation
    }

    fn set_haptics(&mut self, _: DeviceId, _: f32, _: f32, _: f32) {}
    fn stop_haptics(&mut self, _: DeviceId) {}
}

fn named_gamepad_provider() -> NamedGamepadProvider {
    NamedGamepadProvider(MockProvider::with_devices(vec![DeviceInfo {
        id: DeviceId(100),
        device_type: "Gamepad",
        name: "Test pad".to_string(),
        controls: Vec::new(),
    }]))
}

#[test]
fn gamepad_state_uses_the_connected_device_info() {
    let mut provider = named_gamepad_provider();
    provider.0.enqueue(RawInputEvent {
        device_id: DeviceId(100),
        control_path: "Gamepad/South".to_string(),
        value: ActionValue::Bool(true),
    });
    let mut input = InputResource::new();
    input.set_provider(Box::new(provider));
    input.poll_tick().unwrap();

    let pad = &input.raw_state.gamepads[0];
    assert_eq!(pad.name, "Test pad");
    assert_eq!(pad.model, crate::types::GamepadModel::PlayStation);
    assert!(pad.connected);
    input.poll_tick().unwrap();
    assert_eq!(input.raw_state.gamepads.len(), 1);
}

#[test]
fn a_connected_gamepad_has_metadata_before_its_first_input() {
    let mut input = InputResource::new();
    input.set_provider(Box::new(named_gamepad_provider()));
    input.poll_tick().unwrap();
    let pad = &input.raw_state.gamepads[0];
    assert_eq!(pad.name, "Test pad");
    assert_eq!(pad.model, crate::types::GamepadModel::PlayStation);
}
