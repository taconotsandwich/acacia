use std::collections::{HashMap, HashSet};

use crate::mapping::ActionMapSet;
use crate::types::{custom_value_type_id, ActionValue, ActionValueType, ControlBindingKind};

use crate::control_path::{ControlPathInterner, DeviceId};
use crate::provider::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};

#[derive(Clone)]
pub struct ExpectedControl {
    pub name: &'static str,
    pub binding_kind: ControlBindingKind,
    pub value_type: ActionValueType,
}

impl ExpectedControl {
    pub fn new(name: &'static str, binding_kind: ControlBindingKind) -> Self {
        Self {
            name,
            binding_kind,
            value_type: ActionValueType::from_binding_kind(binding_kind),
        }
    }

    pub fn typed(
        name: &'static str,
        binding_kind: ControlBindingKind,
        value_type: ActionValueType,
    ) -> Self {
        Self {
            name,
            binding_kind,
            value_type,
        }
    }
}

pub struct ExpectedDevice {
    pub id: DeviceId,
    pub device_type: &'static str,
    pub controls: Vec<ExpectedControl>,
}

pub struct ExpectedScheme {
    pub name: &'static str,
    pub devices: Vec<&'static str>,
}

pub fn assert_provider_descriptors(
    provider: &dyn InputProvider,
    expected_devices: &[ExpectedDevice],
    expected_schemes: &[ExpectedScheme],
) {
    let errors = descriptor_errors(provider.devices(), expected_devices, expected_schemes);
    assert!(
        errors.is_empty(),
        "provider descriptor conformance failed:\n{}",
        errors.join("\n")
    );
}

pub fn descriptor_errors(
    devices: &[DeviceInfo],
    expected_devices: &[ExpectedDevice],
    expected_schemes: &[ExpectedScheme],
) -> Vec<String> {
    let mut errors = Vec::new();
    let mut device_ids = HashSet::new();

    for device in devices {
        if !device_ids.insert(device.id) {
            errors.push(format!("duplicate device id: {}", device.id.0));
        }
        if !is_valid_device_type(device.device_type) {
            errors.push(format!(
                "invalid device type for device {}: '{}'",
                device.id.0, device.device_type
            ));
        }

        let mut paths = HashSet::new();
        for control in &device.controls {
            if !is_valid_control_name(control.name) {
                errors.push(format!(
                    "invalid control name for device {}: '{}'",
                    device.id.0, control.name
                ));
            }
            let path = control_path(device.device_type, control.name);
            if !paths.insert(path.clone()) {
                errors.push(format!(
                    "duplicate control path for device {}: {path}",
                    device.id.0
                ));
            }
        }
    }

    for expected in expected_devices {
        let Some(actual) = devices.iter().find(|device| device.id == expected.id) else {
            errors.push(format!("missing expected device id: {}", expected.id.0));
            continue;
        };

        if actual.device_type != expected.device_type {
            errors.push(format!(
                "device {} type mismatch: expected '{}', got '{}'",
                expected.id.0, expected.device_type, actual.device_type
            ));
        }

        if actual.controls.len() != expected.controls.len() {
            errors.push(format!(
                "device {} control count mismatch: expected {}, got {}",
                expected.id.0,
                expected.controls.len(),
                actual.controls.len()
            ));
        }

        let actual_controls: HashMap<&str, &ControlInfo> = actual
            .controls
            .iter()
            .map(|control| (control.name, control))
            .collect();
        for expected_control in &expected.controls {
            let Some(actual_control) = actual_controls.get(expected_control.name) else {
                errors.push(format!(
                    "device {} missing control: {}",
                    expected.id.0, expected_control.name
                ));
                continue;
            };
            if actual_control.binding_kind != expected_control.binding_kind {
                errors.push(format!(
                    "control {}/{} binding kind mismatch: expected {:?}, got {:?}",
                    actual.device_type,
                    expected_control.name,
                    expected_control.binding_kind,
                    actual_control.binding_kind
                ));
            }
            if actual_control.value_type != expected_control.value_type {
                errors.push(format!(
                    "control {}/{} value type mismatch: expected {:?}, got {:?}",
                    actual.device_type,
                    expected_control.name,
                    expected_control.value_type,
                    actual_control.value_type
                ));
            }
        }
    }

    for scheme in expected_schemes {
        if scheme.name.trim().is_empty() {
            errors.push("scheme name cannot be empty".to_string());
        }
        for device_type in &scheme.devices {
            if !devices
                .iter()
                .any(|device| device.device_type == *device_type)
            {
                errors.push(format!(
                    "scheme '{}' references provider device type '{}' that is not declared",
                    scheme.name, device_type
                ));
            }
        }
    }

    errors
}

/// Checks `events` against `devices`; `controls` is the interner the
/// provider was polled with.
pub fn assert_events_match_descriptors(
    devices: &[DeviceInfo],
    events: &[RawInputEvent],
    controls: &ControlPathInterner,
    action_maps: Option<&ActionMapSet>,
) {
    let errors = event_errors(devices, events, controls, action_maps);
    assert!(
        errors.is_empty(),
        "provider event conformance failed:\n{}",
        errors.join("\n")
    );
}

pub fn event_errors(
    devices: &[DeviceInfo],
    events: &[RawInputEvent],
    controls: &ControlPathInterner,
    action_maps: Option<&ActionMapSet>,
) -> Vec<String> {
    let mut errors = Vec::new();

    for event in events {
        let Some(path) = controls.resolve(event.control.0) else {
            errors.push(format!("event control {} is not interned", event.control.0));
            continue;
        };
        let Some((device_type, control_name)) = path.split_once('/') else {
            errors.push(format!(
                "event path '{path}' is missing a device/control separator"
            ));
            continue;
        };
        let Some(device) = devices
            .iter()
            .find(|device| device.id == event.device_id && device.device_type == device_type)
        else {
            errors.push(format!(
                "event path '{path}' references undeclared device id {}",
                event.device_id.0
            ));
            continue;
        };
        let Some(control) = device
            .controls
            .iter()
            .find(|control| control.name == control_name)
        else {
            errors.push(format!("event path '{path}' references undeclared control"));
            continue;
        };
        if !value_matches_type(&control.value_type, &event.value, action_maps) {
            errors.push(format!(
                "event path '{path}' value {:?} does not match declared value type {:?}",
                event.value, control.value_type
            ));
        }
    }

    errors
}

fn value_matches_type(
    expected: &ActionValueType,
    value: &ActionValue,
    action_maps: Option<&ActionMapSet>,
) -> bool {
    match (expected, value) {
        (ActionValueType::None, ActionValue::None) => true,
        (ActionValueType::Button, ActionValue::Bool(_)) => true,
        (ActionValueType::Axis, ActionValue::Axis(_)) => true,
        (ActionValueType::Vector2, ActionValue::Vector2(_)) => true,
        (ActionValueType::Vector3, ActionValue::Vector3(_)) => true,
        (ActionValueType::Quaternion, ActionValue::Quaternion(_)) => true,
        (ActionValueType::Pose, ActionValue::Pose { .. }) => true,
        (
            ActionValueType::Custom(name),
            ActionValue::Custom {
                type_id,
                schema_hash,
                bytes,
                ..
            },
        ) => {
            if *type_id != custom_value_type_id(name) {
                return false;
            }
            action_maps
                .is_none_or(|maps| maps.validate_custom_payload(*type_id, *schema_hash, bytes))
        }
        _ => false,
    }
}

fn control_path(device_type: &str, control_name: &str) -> String {
    format!("{device_type}/{control_name}")
}

fn is_valid_device_type(device_type: &str) -> bool {
    !device_type.is_empty() && !device_type.contains('/')
}

fn is_valid_control_name(control_name: &str) -> bool {
    !control_name.is_empty() && !control_name.split('/').any(str::is_empty)
}
