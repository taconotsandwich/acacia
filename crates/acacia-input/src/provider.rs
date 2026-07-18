use crate::control_path::DeviceId;
use crate::types::{ActionValue, ActionValueType, ControlBindingKind};

pub struct RawInputEvent {
    pub device_id: DeviceId,
    pub control_path: String,
    pub value: ActionValue,
}

#[derive(Clone)]
pub struct ControlInfo {
    pub name: &'static str,
    pub binding_kind: ControlBindingKind,
    pub value_type: ActionValueType,
}

impl ControlInfo {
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

#[derive(Clone)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub device_type: &'static str,
    pub name: String,
    pub controls: Vec<ControlInfo>,
}

pub trait InputProvider: Send + Sync {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>);
    fn devices(&self) -> &[DeviceInfo];
    fn set_haptics(&mut self, device_id: DeviceId, low: f32, high: f32, duration_secs: f32);
    fn stop_haptics(&mut self, device_id: DeviceId);
}

pub struct InputProviderRegistry {
    providers: Vec<Box<dyn InputProvider>>,
    devices: Vec<DeviceInfo>,
}

impl InputProviderRegistry {
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
            devices: Vec::new(),
        }
    }

    pub fn add(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.push(provider);
        self.refresh_devices();
    }

    pub fn replace_with(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.clear();
        self.providers.push(provider);
        self.refresh_devices();
    }

    pub fn clear(&mut self) {
        self.providers.clear();
        self.devices.clear();
    }

    fn refresh_devices(&mut self) -> bool {
        if devices_match_providers(&self.devices, &self.providers) {
            return false;
        }
        self.devices.clear();
        for provider in &self.providers {
            self.devices.extend(provider.devices().iter().cloned());
        }
        true
    }
}

fn devices_match_providers(cached: &[DeviceInfo], providers: &[Box<dyn InputProvider>]) -> bool {
    let mut cached = cached.iter();
    for provider in providers {
        for device in provider.devices() {
            let Some(actual) = cached.next() else {
                return false;
            };
            if !device_info_matches(actual, device) {
                return false;
            }
        }
    }
    cached.next().is_none()
}

fn device_info_matches(a: &DeviceInfo, b: &DeviceInfo) -> bool {
    a.id == b.id
        && a.device_type == b.device_type
        && a.name == b.name
        && a.controls.len() == b.controls.len()
        && a.controls
            .iter()
            .zip(&b.controls)
            .all(|(a, b)| control_info_matches(a, b))
}

fn control_info_matches(a: &ControlInfo, b: &ControlInfo) -> bool {
    a.name == b.name && a.binding_kind == b.binding_kind && a.value_type == b.value_type
}

impl Default for InputProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl InputProvider for InputProviderRegistry {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>) {
        for provider in &mut self.providers {
            provider.poll(events);
        }
        self.refresh_devices();
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, device_id: DeviceId, low: f32, high: f32, duration_secs: f32) {
        for provider in &mut self.providers {
            if provider
                .devices()
                .iter()
                .any(|device| device.id == device_id)
            {
                provider.set_haptics(device_id, low, high, duration_secs);
                return;
            }
        }
    }

    fn stop_haptics(&mut self, device_id: DeviceId) {
        for provider in &mut self.providers {
            if provider
                .devices()
                .iter()
                .any(|device| device.id == device_id)
            {
                provider.stop_haptics(device_id);
                return;
            }
        }
    }
}

pub struct NullProvider;

impl InputProvider for NullProvider {
    fn poll(&mut self, _events: &mut Vec<RawInputEvent>) {}

    fn devices(&self) -> &[DeviceInfo] {
        &[]
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

pub struct MockProvider {
    queue: Vec<RawInputEvent>,
    devices: Vec<DeviceInfo>,
}

impl MockProvider {
    pub fn new() -> Self {
        Self {
            queue: Vec::new(),
            devices: Vec::new(),
        }
    }

    pub fn with_devices(devices: Vec<DeviceInfo>) -> Self {
        Self {
            queue: Vec::new(),
            devices,
        }
    }

    pub fn enqueue(&mut self, event: RawInputEvent) {
        self.queue.push(event);
    }

    pub fn with_keyboard_and_mouse() -> Self {
        let keyboard = DeviceInfo {
            id: DeviceId(0),
            device_type: "Keyboard",
            name: "Keyboard".to_string(),
            controls: vec![
                ControlInfo::new("Space", ControlBindingKind::Button),
                ControlInfo::new("Enter", ControlBindingKind::Button),
                ControlInfo::new("Escape", ControlBindingKind::Button),
                ControlInfo::new("W", ControlBindingKind::Button),
                ControlInfo::new("A", ControlBindingKind::Button),
                ControlInfo::new("S", ControlBindingKind::Button),
                ControlInfo::new("D", ControlBindingKind::Button),
            ],
        };

        let mouse = DeviceInfo {
            id: DeviceId(1),
            device_type: "Mouse",
            name: "Mouse".to_string(),
            controls: vec![
                ControlInfo::new("LeftButton", ControlBindingKind::Button),
                ControlInfo::new("RightButton", ControlBindingKind::Button),
                ControlInfo::new("MiddleButton", ControlBindingKind::Button),
                ControlInfo::new("Delta", ControlBindingKind::Vector2),
                ControlInfo::new("ScrollDelta", ControlBindingKind::Vector2),
            ],
        };

        Self {
            queue: Vec::new(),
            devices: vec![keyboard, mouse],
        }
    }
}

impl Default for MockProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl InputProvider for MockProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>) {
        events.append(&mut self.queue);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

#[cfg(any(test, feature = "test-support"))]
pub mod conformance {
    use std::collections::{HashMap, HashSet};

    use crate::mapping::ActionMapSet;
    use crate::types::{custom_value_type_id, ActionValue, ActionValueType, ControlBindingKind};

    use super::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};
    use crate::control_path::DeviceId;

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

    pub fn assert_events_match_descriptors(
        devices: &[DeviceInfo],
        events: &[RawInputEvent],
        action_maps: Option<&ActionMapSet>,
    ) {
        let errors = event_errors(devices, events, action_maps);
        assert!(
            errors.is_empty(),
            "provider event conformance failed:\n{}",
            errors.join("\n")
        );
    }

    pub fn event_errors(
        devices: &[DeviceInfo],
        events: &[RawInputEvent],
        action_maps: Option<&ActionMapSet>,
    ) -> Vec<String> {
        let mut errors = Vec::new();

        for event in events {
            let Some((device_type, control_name)) = event.control_path.split_once('/') else {
                errors.push(format!(
                    "event path '{}' is missing a device/control separator",
                    event.control_path
                ));
                continue;
            };
            let Some(device) = devices
                .iter()
                .find(|device| device.id == event.device_id && device.device_type == device_type)
            else {
                errors.push(format!(
                    "event path '{}' references undeclared device id {}",
                    event.control_path, event.device_id.0
                ));
                continue;
            };
            let Some(control) = device
                .controls
                .iter()
                .find(|control| control.name == control_name)
            else {
                errors.push(format!(
                    "event path '{}' references undeclared control",
                    event.control_path
                ));
                continue;
            };
            if !value_matches_type(&control.value_type, &event.value, action_maps) {
                errors.push(format!(
                    "event path '{}' value {:?} does not match declared value type {:?}",
                    event.control_path, event.value, control.value_type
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
}

#[cfg(test)]
mod tests;
