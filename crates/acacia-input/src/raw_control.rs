use crate::InputValue;
use crate::control_path::{ControlId, ControlPathInterner};
use crate::raw::RawDeviceState;
use acacia_core::Vector2;

pub fn resolve_control_value(path: &str, raw_state: &RawDeviceState, interner: &ControlPathInterner) -> InputValue {
    let parts: Vec<&str> = path.splitn(3, '/').collect();
    if parts.len() < 2 {
        return InputValue::default();
    }

    let device_type = parts[0];
    let control_name = if parts.len() >= 3 { parts[2] } else { parts[1] };

    match device_type {
        "Keyboard" => {
            let Some(id) = interner.lookup(path) else {
                return InputValue::Button(false);
            };
            InputValue::Button(raw_state.keyboard.is_held(ControlId(id)))
        }

        "Mouse" => match control_name {
            "Position" => InputValue::Vector2(Vector2::from_array(raw_state.mouse.position)),
            "Delta" => InputValue::Vector2(Vector2::from_array(raw_state.mouse.delta)),
            "ScrollDelta" => InputValue::Vector2(Vector2::from_array(raw_state.mouse.scroll_delta)),
            _ => {
                let Some(id) = interner.lookup(path) else {
                    return InputValue::Button(false);
                };
                InputValue::Button(raw_state.mouse.is_held(ControlId(id)))
            }
        },

        "Gamepad" => raw_state
            .gamepads
            .iter()
            .find(|pad| pad.connected)
            .map_or_else(InputValue::default, |pad| {
                resolve_gamepad_control_value(path, pad, interner)
            }),

        "TouchScreen" => {
            let touch = &raw_state.touch;
            if parts.len() == 2 {
                match parts[1] {
                    "TouchCount" => InputValue::Axis(touch.touch_count as f32),
                    "PrimaryPosition" => InputValue::Vector2(Vector2::from_array(touch.primary_position())),
                    _ => InputValue::default(),
                }
            } else {
                let finger_segment = parts[1];
                let Some(index) = parse_finger_index(finger_segment) else {
                    return InputValue::default();
                };
                if index >= crate::raw::touch::MAX_FINGERS {
                    return InputValue::default();
                }
                let finger = &touch.fingers[index];
                match control_name {
                    "Position" => InputValue::Vector2(Vector2::from_array(finger.position)),
                    "Delta" => InputValue::Vector2(Vector2::from_array(finger.delta)),
                    "Pressure" => InputValue::Axis(finger.pressure),
                    "Radius" => InputValue::Axis(finger.radius),
                    "Phase" => InputValue::Axis(crate::raw::touch::phase_control_value(finger.phase)),
                    _ => InputValue::default(),
                }
            }
        }

        _ => {
            let Some(id) = interner.lookup(path) else {
                return InputValue::default();
            };
            raw_state.generic(ControlId(id)).unwrap_or_default()
        }
    }
}

fn parse_finger_index(segment: &str) -> Option<usize> {
    segment.strip_prefix("Finger")?.parse().ok()
}

pub(crate) fn stick_axes(path: &str) -> Option<[&'static str; 2]> {
    match path {
        "Gamepad/LeftStick" => Some(["Gamepad/LeftStickX", "Gamepad/LeftStickY"]),
        "Gamepad/RightStick" => Some(["Gamepad/RightStickX", "Gamepad/RightStickY"]),
        _ => None,
    }
}

pub(crate) fn resolve_gamepad_control_value(
    path: &str,
    gamepad: &crate::raw::GamepadState,
    interner: &ControlPathInterner,
) -> InputValue {
    if let Some(axes) = stick_axes(path) {
        return InputValue::Vector2(Vector2::from_array(
            axes.map(|axis| interner.lookup(axis).map_or(0.0, |id| gamepad.axis(ControlId(id)))),
        ));
    }
    let Some(id) = interner.lookup(path).map(ControlId) else {
        return InputValue::Button(false);
    };
    gamepad.axes.get(&id).map_or_else(
        || InputValue::Button(gamepad.is_held(id)),
        |value| InputValue::Axis(*value),
    )
}
