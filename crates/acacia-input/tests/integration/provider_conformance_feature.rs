use acacia_input::provider::{
    ControlInfo, DeviceInfo, InputProvider, MockProvider, QueuedInputEvent,
};
use acacia_input::provider_conformance::{
    assert_events_match_descriptors, assert_provider_descriptors, event_errors, ExpectedControl,
    ExpectedDevice, ExpectedScheme,
};
use acacia_input::{ActionValue, ControlBindingKind, ControlPathInterner, DeviceId};

#[test]
fn provider_conformance_feature_is_publicly_usable() {
    let devices = vec![DeviceInfo {
        id: DeviceId(42),
        device_type: "XRController",
        name: "XR Left".to_string(),
        platform_user: None,
        controls: vec![ControlInfo::new("Trigger", ControlBindingKind::Axis)],
    }];
    let mut provider = MockProvider::with_devices(devices.clone());

    assert_provider_descriptors(
        &provider,
        &[ExpectedDevice {
            id: DeviceId(42),
            device_type: "XRController",
            controls: vec![ExpectedControl::new("Trigger", ControlBindingKind::Axis)],
        }],
        &[ExpectedScheme {
            name: "XR",
            devices: vec!["XRController"],
        }],
    );

    provider.enqueue(QueuedInputEvent {
        device_id: DeviceId(42),
        control_path: "XRController/Trigger".into(),
        value: ActionValue::Axis(0.75),
    });

    let mut events = Vec::new();
    let mut text_events = Vec::new();
    let mut controls = ControlPathInterner::new();
    provider.poll(&mut events, &mut text_events, &mut controls);
    assert_events_match_descriptors(&devices, &events, &controls, None);

    let wrong_kind = [QueuedInputEvent {
        device_id: DeviceId(42),
        control_path: "XRController/Trigger".into(),
        value: ActionValue::Bool(true),
    }
    .intern(&mut controls)];
    let errors = event_errors(&devices, &wrong_kind, &controls, None);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("does not match declared value type"));
}
