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
            match path {
                "Gamepad/LeftStick" => {
                    return ActionValue::Vector2(gamepad.stick(crate::GamepadStick::Left, interner))
                }
                "Gamepad/RightStick" => {
                    return ActionValue::Vector2(
                        gamepad.stick(crate::GamepadStick::Right, interner),
                    )
                }
                _ => {}
            }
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

#[cfg(test)]
pub(super) fn resolve_composite(
    composite: &CompositeBinding,
    raw_state: &RawDeviceState,
    interner: &ControlPathInterner,
) -> ActionValue {
    resolve_composite_with(composite, |path| {
        resolve_control_value(path, raw_state, interner)
    })
}

pub(super) struct ControlValues<'a> {
    pub raw_state: &'a RawDeviceState,
    pub interner: &'a ControlPathInterner,
    pub blocked: &'a crate::hash::HashSet<String>,
}

impl ControlValues<'_> {
    pub fn unavailable(&self, source: &super::BindingSource) -> bool {
        match source {
            super::BindingSource::Simple { path } => self.path_unavailable(path),
            super::BindingSource::Composite(CompositeBinding::OneModifier {
                modifier,
                binding,
            }) => self.path_unavailable(modifier) || self.path_unavailable(binding),
            super::BindingSource::Composite(CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding,
            }) => {
                self.path_unavailable(modifier1)
                    || self.path_unavailable(modifier2)
                    || self.path_unavailable(binding)
            }
            _ => super::blocking::control_paths(source)
                .iter()
                .all(|path| self.path_unavailable(path)),
        }
    }

    fn path_unavailable(&self, path: &str) -> bool {
        self.blocked.contains(path)
            || stick_axes(path)
                .is_some_and(|axes| axes.iter().all(|axis| self.blocked.contains(*axis)))
    }

    fn read(&self, path: &str) -> ActionValue {
        masked_control_value(path, self.blocked, |path| {
            resolve_control_value(path, self.raw_state, self.interner)
        })
    }

    pub fn source(&self, source: &super::BindingSource) -> ActionValue {
        match source {
            super::BindingSource::Simple { path } => self.read(path),
            super::BindingSource::Composite(composite) => {
                resolve_composite_with(composite, |path| self.read(path))
            }
        }
    }
}

pub(super) fn resolve_composite_with(
    composite: &CompositeBinding,
    read: impl Fn(&str) -> ActionValue,
) -> ActionValue {
    match composite {
        CompositeBinding::Wasd => {
            let up = bool_value(read("Keyboard/W"));
            let down = bool_value(read("Keyboard/S"));
            let left = bool_value(read("Keyboard/A"));
            let right = bool_value(read("Keyboard/D"));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::ArrowKeys => {
            let up = bool_value(read("Keyboard/ArrowUp"));
            let down = bool_value(read("Keyboard/ArrowDown"));
            let left = bool_value(read("Keyboard/ArrowLeft"));
            let right = bool_value(read("Keyboard/ArrowRight"));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::DpadButtons => {
            let up = bool_value(read("Gamepad/DpadUp"));
            let down = bool_value(read("Gamepad/DpadDown"));
            let left = bool_value(read("Gamepad/DpadLeft"));
            let right = bool_value(read("Gamepad/DpadRight"));
            combine_directions(up, down, left, right)
        }

        CompositeBinding::TwoKey { negative, positive } => {
            let neg = bool_value(read(negative));
            let pos = bool_value(read(positive));
            let v = (pos as i32 - neg as i32) as f32;
            ActionValue::Axis(v)
        }

        CompositeBinding::Custom {
            up,
            down,
            left,
            right,
        } => {
            let u = bool_value(read(up));
            let d = bool_value(read(down));
            let l = bool_value(read(left));
            let r = bool_value(read(right));
            combine_directions(u, d, l, r)
        }

        CompositeBinding::OneModifier { modifier, binding } => {
            let mod_held = bool_value(read(modifier));
            if !mod_held {
                return ActionValue::default();
            }
            read(binding)
        }

        CompositeBinding::TwoModifier {
            modifier1,
            modifier2,
            binding,
        } => {
            let mod1_held = bool_value(read(modifier1));
            let mod2_held = bool_value(read(modifier2));
            if !mod1_held || !mod2_held {
                return ActionValue::default();
            }
            read(binding)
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

pub(super) fn stick_axes(path: &str) -> Option<[&'static str; 2]> {
    match path {
        "Gamepad/LeftStick" => Some(["Gamepad/LeftStickX", "Gamepad/LeftStickY"]),
        "Gamepad/RightStick" => Some(["Gamepad/RightStickX", "Gamepad/RightStickY"]),
        _ => None,
    }
}

pub(super) fn masked_control_value(
    path: &str,
    blocked: &crate::hash::HashSet<String>,
    read: impl Fn(&str) -> ActionValue,
) -> ActionValue {
    if blocked.contains(path) {
        return ActionValue::None;
    }
    if let Some(axes) = stick_axes(path) {
        return ActionValue::Vector2(axes.map(|axis| {
            if blocked.contains(axis) {
                0.0
            } else {
                read(axis).as_f32()
            }
        }));
    }
    read(path)
}
