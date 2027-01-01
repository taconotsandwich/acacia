use acacia_input::provider::{ControlInfo, InputDeviceDescription, InputProvider, MockProvider, QueuedInputEvent};
use acacia_input::provider_conformance::{
    ExpectedControl, ExpectedDevice, ExpectedScheme, assert_events_match_descriptors, assert_provider_descriptors,
    event_errors,
};
use acacia_input::{ControlPathInterner, InputControlBindingKind, InputDeviceId, InputValue};

#[test]
fn provider_conformance_feature_is_publicly_usable() {
    let devices = vec![InputDeviceDescription {
        id: InputDeviceId(42),
        layout: "XRController".into(),
        name: "XR Left".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::new("Trigger", InputControlBindingKind::Axis)],
    }];
    let mut provider = MockProvider::with_devices(devices.clone());

    assert_provider_descriptors(
        &provider,
        &[ExpectedDevice {
            id: InputDeviceId(42),
            layout: "XRController",
            controls: vec![ExpectedControl::new("Trigger", InputControlBindingKind::Axis)],
        }],
        &[ExpectedScheme {
            name: "XR",
            devices: vec!["XRController"],
        }],
    );

    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(42),
        control_path: "XRController/Trigger".into(),
        value: InputValue::Axis(0.75),
    });

    let mut events = Vec::new();
    let mut text_events = Vec::new();
    let mut controls = ControlPathInterner::new();
    provider.poll(&mut events, &mut text_events, &mut controls);
    assert_events_match_descriptors(&devices, &events, &controls, None);

    let wrong_kind = [QueuedInputEvent {
        device_id: InputDeviceId(42),
        control_path: "XRController/Trigger".into(),
        value: InputValue::Button(true),
    }
    .intern(&mut controls)];
    let errors = event_errors(&devices, &wrong_kind, &controls, None);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("does not match declared value type"));
}
