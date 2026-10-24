use super::*;
#[cfg(test)]
use crate::control_path::ControlPathInterner;
#[cfg(test)]
use crate::raw::RawDeviceState;
#[cfg(test)]
use crate::raw_control::resolve_control_value;
use crate::raw_control::stick_axes;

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

pub(super) fn resolve_composite_with(
    composite: &CompositeBinding,
    read: impl Fn(&str) -> ActionValue,
) -> ActionValue {
    match composite {
        CompositeBinding::TwoKey { negative, positive } => {
            let neg = bool_value(read(negative));
            let pos = bool_value(read(positive));
            let v = (pos as i32 - neg as i32) as f32;
            ActionValue::Axis(v)
        }

        CompositeBinding::Directions {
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
