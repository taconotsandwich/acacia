use crate::control_path::{ControlId, ControlPathInterner};
use crate::raw::RawDeviceState;
use crate::ActionValue;

pub fn resolve_control_value(
    path: &str,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> ActionValue {
    let parts: Vec<&str> = path.splitn(3, '/').collect();
    if parts.len() < 2 {
        return ActionValue::default();
    }

    let device_type = parts[0];
    let control_name = if parts.len() >= 3 { parts[2] } else { parts[1] };

    match device_type {
        "Keyboard" => {
            let Some(id) = interner.lookup(path) else {
                return ActionValue::Bool(false);
            };
            ActionValue::Bool(raw_state.keyboard.is_held(ControlId(id)))
        }

        "Mouse" => match control_name {
            "Position" => ActionValue::Vector2(raw_state.mouse.position),
            "Delta" => ActionValue::Vector2(raw_state.mouse.delta),
            "ScrollDelta" => ActionValue::Vector2(raw_state.mouse.scroll_delta),
            _ => {
                let Some(id) = interner.lookup(path) else {
                    return ActionValue::Bool(false);
                };
                ActionValue::Bool(raw_state.mouse.is_held(ControlId(id)))
            }
        },

        "Gamepad" => raw_state
            .gamepads
            .iter()
            .find(|pad| pad.connected)
            .map_or_else(ActionValue::default, |pad| {
                resolve_gamepad_control_value(path, pad, interner)
            }),

        "TouchScreen" => {
            let touch = &raw_state.touch;
            if parts.len() == 2 {
                match parts[1] {
                    "TouchCount" => ActionValue::Axis(touch.touch_count as f32),
                    "PrimaryPosition" => ActionValue::Vector2(touch.primary_position()),
                    _ => ActionValue::default(),
                }
            } else {
                let finger_segment = parts[1];
                let Some(index) = parse_finger_index(finger_segment) else {
                    return ActionValue::default();
                };
                if index >= crate::raw::touch::MAX_FINGERS {
                    return ActionValue::default();
                }
                let finger = &touch.fingers[index];
                match control_name {
                    "Position" => ActionValue::Vector2(finger.position),
                    "Delta" => ActionValue::Vector2(finger.delta),
                    "Pressure" => ActionValue::Axis(finger.pressure),
                    "Radius" => ActionValue::Axis(finger.radius),
                    "Phase" => ActionValue::Axis(finger.phase as i32 as f32),
                    _ => ActionValue::default(),
                }
            }
        }

        _ => {
            let Some(id) = interner.lookup(path) else {
                return ActionValue::default();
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
) -> ActionValue {
    if let Some(axes) = stick_axes(path) {
        return ActionValue::Vector2(axes.map(|axis| {
            interner
                .lookup(axis)
                .map_or(0.0, |id| gamepad.axis(ControlId(id)))
        }));
    }
    let Some(id) = interner.lookup(path).map(ControlId) else {
        return ActionValue::Bool(false);
    };
    gamepad.axes.get(&id).map_or_else(
        || ActionValue::Bool(gamepad.is_held(id)),
        |value| ActionValue::Axis(*value),
    )
}
