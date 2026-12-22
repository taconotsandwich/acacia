use super::InputState;
use crate::raw::RawDeviceState;
use crate::{ControlId, InputDeviceId, InputProvider, InputValue};

impl InputState {
    /// Whether a provider lists a device of `layout`.
    pub fn has_device(&self, layout: &str) -> bool {
        self.providers.devices().iter().any(|device| device.layout == layout)
    }

    pub fn device_raw_state(&self, device: InputDeviceId) -> Option<&RawDeviceState> {
        self.physical.get(device).map(|device| &device.raw)
    }

    pub fn device_control_value(&self, device: InputDeviceId, control: ControlId) -> InputValue {
        let Some(path) = self.interner.resolve(control.0) else {
            return InputValue::None;
        };
        let value = self.device_raw_state(device).map_or(InputValue::None, |raw| {
            crate::raw_control::resolve_control_value(path, raw, &self.interner)
        });
        let kind = self.layouts.control(path).map(|control| control.control.value);
        match (kind, value) {
            (Some(crate::layout::LayoutValue::Axis), InputValue::Bool(false)) => InputValue::Axis(0.0),
            (Some(kind), InputValue::None) => match kind {
                crate::layout::LayoutValue::Button => InputValue::Bool(false),
                crate::layout::LayoutValue::Axis => InputValue::Axis(0.0),
                crate::layout::LayoutValue::Vector2 => InputValue::Vector2([0.0; 2]),
                crate::layout::LayoutValue::Vector3 => InputValue::Vector3([0.0; 3]),
                crate::layout::LayoutValue::Quaternion => InputValue::Quaternion([0.0, 0.0, 0.0, 1.0]),
                crate::layout::LayoutValue::Pose => InputValue::Pose {
                    position: [0.0; 3],
                    rotation: [0.0, 0.0, 0.0, 1.0],
                },
            },
            (_, value) => value,
        }
    }

    pub fn device_control_edge(&self, device: InputDeviceId, control: ControlId, started: bool) -> bool {
        let Some(raw) = self.device_raw_state(device) else {
            return false;
        };
        let Some((layout, _)) = self.interner.resolve(control.0).and_then(|path| path.split_once('/')) else {
            return false;
        };
        match layout {
            "Keyboard" => {
                if started {
                    raw.keyboard.is_down(control)
                } else {
                    raw.keyboard.is_up(control)
                }
            }
            "Mouse" => {
                if started {
                    raw.mouse.is_down(control)
                } else {
                    raw.mouse.is_up(control)
                }
            }
            "Gamepad" => raw.gamepads.iter().any(|pad| {
                if started {
                    pad.is_down(control)
                } else {
                    pad.is_up(control)
                }
            }),
            _ => {
                if started {
                    raw.generic_started.contains(&control)
                } else {
                    raw.generic_canceled.contains(&control)
                }
            }
        }
    }
}
