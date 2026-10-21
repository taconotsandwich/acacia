use super::*;
use crate::control_path::{ControlId, ControlPathInterner};
use crate::raw::RawDeviceState;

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

        "Gamepad" => {
            let Some(gamepad) = raw_state.gamepads.iter().find(|g| g.connected) else {
                return ActionValue::default();
            };
            let Some(id) = interner.lookup(path) else {
                return ActionValue::Bool(false);
            };
            let axis_value = gamepad.axes.get(&ControlId(id)).copied();
            if let Some(v) = axis_value {
                ActionValue::Axis(v)
            } else {
                ActionValue::Bool(gamepad.is_held(ControlId(id)))
            }
        }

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

pub(super) fn resolve_composite(
    composite: &CompositeBinding,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> ActionValue {
    match composite {
        CompositeBinding::Wasd => {
            let up = bool_value(resolve_control_value("Keyboard/W", raw_state, interner));
            let down = bool_value(resolve_control_value("Keyboard/S", raw_state, interner));
            let left = bool_value(resolve_control_value("Keyboard/A", raw_state, interner));
            let right = bool_value(resolve_control_value("Keyboard/D", raw_state, interner));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::ArrowKeys => {
            let up = bool_value(resolve_control_value(
                "Keyboard/ArrowUp",
                raw_state,
                interner,
            ));
            let down = bool_value(resolve_control_value(
                "Keyboard/ArrowDown",
                raw_state,
                interner,
            ));
            let left = bool_value(resolve_control_value(
                "Keyboard/ArrowLeft",
                raw_state,
                interner,
            ));
            let right = bool_value(resolve_control_value(
                "Keyboard/ArrowRight",
                raw_state,
                interner,
            ));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::DpadButtons => {
            let up = bool_value(resolve_control_value("Gamepad/DpadUp", raw_state, interner));
            let down = bool_value(resolve_control_value(
                "Gamepad/DpadDown",
                raw_state,
                interner,
            ));
            let left = bool_value(resolve_control_value(
                "Gamepad/DpadLeft",
                raw_state,
                interner,
            ));
            let right = bool_value(resolve_control_value(
                "Gamepad/DpadRight",
                raw_state,
                interner,
            ));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::TwoKey { negative, positive } => {
            let neg = bool_value(resolve_control_value(negative, raw_state, interner));
            let pos = bool_value(resolve_control_value(positive, raw_state, interner));
            let v = (pos as i32 - neg as i32) as f32;
            ActionValue::Axis(v)
        }

        CompositeBinding::Custom {
            up,
            down,
            left,
            right,
        } => {
            let u = bool_value(resolve_control_value(up, raw_state, interner));
            let d = bool_value(resolve_control_value(down, raw_state, interner));
            let l = bool_value(resolve_control_value(left, raw_state, interner));
            let r = bool_value(resolve_control_value(right, raw_state, interner));
            combine_directions(u, d, l, r)
        }

        CompositeBinding::OneModifier { modifier, binding } => {
            let mod_held = bool_value(resolve_control_value(modifier, raw_state, interner));
            if !mod_held {
                return ActionValue::default();
            }
            resolve_control_value(binding, raw_state, interner)
        }

        CompositeBinding::TwoModifier {
            modifier1,
            modifier2,
            binding,
        } => {
            let mod1_held = bool_value(resolve_control_value(modifier1, raw_state, interner));
            let mod2_held = bool_value(resolve_control_value(modifier2, raw_state, interner));
            if !mod1_held || !mod2_held {
                return ActionValue::default();
            }
            resolve_control_value(binding, raw_state, interner)
        }
    }
}

fn bool_value(value: ActionValue) -> bool {
    value.as_bool()
}

fn combine_directions(up: bool, down: bool, left: bool, right: bool) -> ActionValue {
    let x = (right as i32 - left as i32) as f32;
    let y = (up as i32 - down as i32) as f32;
    let mag_sq = x * x + y * y;
    if mag_sq > 1.0 {
        let mag = mag_sq.sqrt();
        ActionValue::Vector2([x / mag, y / mag])
    } else {
        ActionValue::Vector2([x, y])
    }
}
