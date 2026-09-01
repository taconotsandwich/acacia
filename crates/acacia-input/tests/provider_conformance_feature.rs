#![cfg(feature = "test-support")]

use acacia_input::provider::{ControlInfo, DeviceInfo, InputProvider, MockProvider, RawInputEvent};
use acacia_input::provider_conformance::{
    assert_events_match_descriptors, assert_provider_descriptors, event_errors, ExpectedControl,
    ExpectedDevice, ExpectedScheme,
};
use acacia_input::{ActionValue, ControlBindingKind, DeviceId};

#[test]
fn provider_conformance_feature_is_publicly_usable() {
    let devices = vec![DeviceInfo {
        id: DeviceId(42),
        device_type: "XRController",
        name: "XR Left".to_string(),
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

    provider.enqueue(RawInputEvent {
        device_id: DeviceId(42),
        control_path: "XRController/Trigger".to_string(),
        value: ActionValue::Axis(0.75),
    });

    let mut events = Vec::new();
    let mut text_events = Vec::new();
    provider.poll(&mut events, &mut text_events);
    assert_events_match_descriptors(&devices, &events, None);

    let wrong_kind = [RawInputEvent {
        device_id: DeviceId(42),
        control_path: "XRController/Trigger".to_string(),
        value: ActionValue::Bool(true),
    }];
    let errors = event_errors(&devices, &wrong_kind, None);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("does not match declared value type"));
}
