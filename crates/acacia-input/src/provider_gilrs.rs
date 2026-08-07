use std::sync::Mutex;

use crate::hash::HashMap;

use crate::control_path::DeviceId;
use crate::provider::{ControlInfo, DeviceInfo, InputProvider, RawInputEvent};
use crate::types::{ActionValue, ControlBindingKind};

pub struct GilrsProvider {
    gilrs: Mutex<gilrs::Gilrs>,
    devices: Vec<DeviceInfo>,
    id_map: HashMap<gilrs::GamepadId, DeviceId>,
    next_device_id: u32,
}

impl GilrsProvider {
    pub fn new() -> Result<Self, Box<gilrs::Error>> {
        let gilrs_instance = gilrs::Gilrs::new().map_err(Box::new)?;

        let mut provider = Self {
            gilrs: Mutex::new(gilrs_instance),
            devices: Vec::new(),
            id_map: HashMap::default(),
            next_device_id: 100,
        };
        provider.enumerate_connected();
        Ok(provider)
    }

    fn enumerate_connected(&mut self) {
        let gilrs = self.gilrs.get_mut().unwrap();
        let connected: Vec<(gilrs::GamepadId, String)> = gilrs
            .gamepads()
            .filter(|(_, gp)| gp.is_connected())
            .map(|(gid, gp)| (gid, gp.name().to_string()))
            .collect();

        for (gid, name) in connected {
            self.register_device(gid, name);
        }
    }

    fn register_device(&mut self, gid: gilrs::GamepadId, name: String) {
        if self.id_map.contains_key(&gid) {
            return;
        }
        let device_id = DeviceId(self.next_device_id);
        self.next_device_id += 1;
        self.id_map.insert(gid, device_id);

        self.devices.push(DeviceInfo {
            id: device_id,
            device_type: "Gamepad",
            name,
            controls: gamepad_controls(),
        });
    }

    fn remove_device(&mut self, gid: gilrs::GamepadId) {
        if let Some(device_id) = self.id_map.remove(&gid) {
            self.devices.retain(|d| d.id != device_id);
        }
    }
}

enum DeferredDeviceOp {
    Add(gilrs::GamepadId, String),
    Remove(gilrs::GamepadId),
}

impl InputProvider for GilrsProvider {
    fn poll(&mut self, events: &mut Vec<RawInputEvent>) {
        let gilrs = self.gilrs.get_mut().unwrap();

        // Collect raw gilrs events into a local buffer so we release the
        // borrow on `gilrs` before mutating the rest of self.
        let mut raw_events: Vec<(gilrs::GamepadId, gilrs::EventType)> = Vec::new();
        while let Some(gilrs::Event { id, event, .. }) = gilrs.next_event() {
            raw_events.push((id, event));
        }

        // Collect names for newly connected gamepads while gilrs is still borrowed.
        let mut deferred_ops: Vec<DeferredDeviceOp> = Vec::new();
        for &(id, ref event) in &raw_events {
            if matches!(event, gilrs::EventType::Connected) {
                let gamepad = gilrs.gamepad(id);
                let name = gamepad.name().to_string();
                deferred_ops.push(DeferredDeviceOp::Add(id, name));
            } else if matches!(event, gilrs::EventType::Disconnected) {
                deferred_ops.push(DeferredDeviceOp::Remove(id));
            }
        }

        // Now process input events using id_map (no borrow on gilrs needed).
        for (id, event) in raw_events {
            let device_id = self.id_map.get(&id).copied().unwrap_or(DeviceId(0));
            match event {
                gilrs::EventType::ButtonPressed(btn, _) => {
                    if let Some(name) = map_button(btn) {
                        events.push(RawInputEvent {
                            device_id,
                            control_path: format!("Gamepad/{name}"),
                            value: ActionValue::Bool(true),
                        });
                    }
                }
                gilrs::EventType::ButtonReleased(btn, _) => {
                    if let Some(name) = map_button(btn) {
                        events.push(RawInputEvent {
                            device_id,
                            control_path: format!("Gamepad/{name}"),
                            value: ActionValue::Bool(false),
                        });
                    }
                }
                gilrs::EventType::AxisChanged(axis, value, _) => {
                    if let Some(name) = map_axis(axis) {
                        events.push(RawInputEvent {
                            device_id,
                            control_path: format!("Gamepad/{name}"),
                            value: ActionValue::Axis(value),
                        });
                    }
                }
                _ => {}
            }
        }

        for op in deferred_ops {
            match op {
                DeferredDeviceOp::Add(gid, name) => self.register_device(gid, name),
                DeferredDeviceOp::Remove(gid) => self.remove_device(gid),
            }
        }
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {
        // gilrs force feedback requires building an effect with gilrs::ff,
        // which needs async scheduling. Left as no-op for initial implementation.
    }

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

fn map_button(btn: gilrs::Button) -> Option<&'static str> {
    match btn {
        gilrs::Button::South => Some("South"),
        gilrs::Button::East => Some("East"),
        gilrs::Button::North => Some("North"),
        gilrs::Button::West => Some("West"),
        gilrs::Button::LeftTrigger => Some("LeftBumper"),
        gilrs::Button::RightTrigger => Some("RightBumper"),
        gilrs::Button::LeftTrigger2 | gilrs::Button::RightTrigger2 => None,
        gilrs::Button::Select => Some("Select"),
        gilrs::Button::Start => Some("Start"),
        gilrs::Button::LeftThumb => Some("LeftStickPress"),
        gilrs::Button::RightThumb => Some("RightStickPress"),
        gilrs::Button::DPadUp => Some("DpadUp"),
        gilrs::Button::DPadDown => Some("DpadDown"),
        gilrs::Button::DPadLeft => Some("DpadLeft"),
        gilrs::Button::DPadRight => Some("DpadRight"),
        gilrs::Button::Mode => Some("Guide"),
        _ => None,
    }
}

fn map_axis(axis: gilrs::Axis) -> Option<&'static str> {
    match axis {
        gilrs::Axis::LeftStickX => Some("LeftStickX"),
        gilrs::Axis::LeftStickY => Some("LeftStickY"),
        gilrs::Axis::RightStickX => Some("RightStickX"),
        gilrs::Axis::RightStickY => Some("RightStickY"),
        gilrs::Axis::LeftZ => Some("LeftTrigger"),
        gilrs::Axis::RightZ => Some("RightTrigger"),
        gilrs::Axis::DPadX => Some("DpadX"),
        gilrs::Axis::DPadY => Some("DpadY"),
        _ => None,
    }
}

fn gamepad_controls() -> Vec<ControlInfo> {
    vec![
        ControlInfo::new("South", ControlBindingKind::Button),
        ControlInfo::new("East", ControlBindingKind::Button),
        ControlInfo::new("North", ControlBindingKind::Button),
        ControlInfo::new("West", ControlBindingKind::Button),
        ControlInfo::new("LeftBumper", ControlBindingKind::Button),
        ControlInfo::new("RightBumper", ControlBindingKind::Button),
        ControlInfo::new("Select", ControlBindingKind::Button),
        ControlInfo::new("Start", ControlBindingKind::Button),
        ControlInfo::new("LeftStickPress", ControlBindingKind::Button),
        ControlInfo::new("RightStickPress", ControlBindingKind::Button),
        ControlInfo::new("DpadUp", ControlBindingKind::Button),
        ControlInfo::new("DpadDown", ControlBindingKind::Button),
        ControlInfo::new("DpadLeft", ControlBindingKind::Button),
        ControlInfo::new("DpadRight", ControlBindingKind::Button),
        ControlInfo::new("Guide", ControlBindingKind::Button),
        ControlInfo::new("LeftStickX", ControlBindingKind::Axis),
        ControlInfo::new("LeftStickY", ControlBindingKind::Axis),
        ControlInfo::new("RightStickX", ControlBindingKind::Axis),
        ControlInfo::new("RightStickY", ControlBindingKind::Axis),
        ControlInfo::new("LeftTrigger", ControlBindingKind::Axis),
        ControlInfo::new("RightTrigger", ControlBindingKind::Axis),
        ControlInfo::new("DpadX", ControlBindingKind::Axis),
        ControlInfo::new("DpadY", ControlBindingKind::Axis),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_gilrs_controls_are_declared_with_matching_value_kinds() {
        let device = DeviceInfo {
            id: DeviceId(100),
            device_type: "Gamepad",
            name: "Gamepad".to_string(),
            controls: gamepad_controls(),
        };
        let controls = device
            .controls
            .iter()
            .map(|control| (control.name, control.binding_kind))
            .collect::<std::collections::HashMap<_, _>>();

        for button in [
            gilrs::Button::South,
            gilrs::Button::East,
            gilrs::Button::North,
            gilrs::Button::West,
            gilrs::Button::LeftTrigger,
            gilrs::Button::RightTrigger,
            gilrs::Button::Select,
            gilrs::Button::Start,
            gilrs::Button::LeftThumb,
            gilrs::Button::RightThumb,
            gilrs::Button::DPadUp,
            gilrs::Button::DPadDown,
            gilrs::Button::DPadLeft,
            gilrs::Button::DPadRight,
            gilrs::Button::Mode,
        ] {
            let name = map_button(button).unwrap();
            assert_eq!(controls.get(name), Some(&ControlBindingKind::Button));
        }

        for axis in [
            gilrs::Axis::LeftStickX,
            gilrs::Axis::LeftStickY,
            gilrs::Axis::RightStickX,
            gilrs::Axis::RightStickY,
            gilrs::Axis::LeftZ,
            gilrs::Axis::RightZ,
            gilrs::Axis::DPadX,
            gilrs::Axis::DPadY,
        ] {
            let name = map_axis(axis).unwrap();
            assert_eq!(controls.get(name), Some(&ControlBindingKind::Axis));
        }

        crate::provider::conformance::assert_events_match_descriptors(
            &[device],
            &[
                RawInputEvent {
                    device_id: DeviceId(100),
                    control_path: "Gamepad/South".to_string(),
                    value: ActionValue::Bool(true),
                },
                RawInputEvent {
                    device_id: DeviceId(100),
                    control_path: "Gamepad/LeftStickX".to_string(),
                    value: ActionValue::Axis(0.5),
                },
                RawInputEvent {
                    device_id: DeviceId(100),
                    control_path: "Gamepad/DpadX".to_string(),
                    value: ActionValue::Axis(1.0),
                },
            ],
            None,
        );
    }

    #[test]
    fn analog_triggers_do_not_emit_button_values_on_axis_controls() {
        assert_eq!(map_button(gilrs::Button::LeftTrigger2), None);
        assert_eq!(map_button(gilrs::Button::RightTrigger2), None);
    }
}
