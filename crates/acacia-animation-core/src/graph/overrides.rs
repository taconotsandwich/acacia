//! Temporary parameter values that leave when their owner exits, without
//! overwriting anything newer. Overrides stack per parameter: the newest write
//! shows, and when the last owner leaves the value from before them returns. A
//! value that differs from the top of a stack was written by something else
//! after it, and that write stands.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::playback::PlaybackOwner;
use acacia_value::{Value, ValueShape};
use serde::{Deserialize, Serialize};

use super::parameter::{AnimationParameters, ParameterLayout};

/// How many owned values one animator holds at a time, across all parameters.
pub const MAX_PARAMETER_OVERRIDES: usize = 64;

fn is_override_shape(shape: ValueShape) -> bool {
    matches!(
        shape,
        ValueShape::Float | ValueShape::Bool | ValueShape::Int | ValueShape::Vec3
    )
}

fn same_value(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Float(left), Value::Float(right)) => (*left as f32).to_bits() == (*right as f32).to_bits(),
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::Int(left), Value::Int(right)) => left == right,
        (Value::Vec3(left), Value::Vec3(right)) => {
            left.to_array().map(f32::to_bits) == right.to_array().map(f32::to_bits)
        }
        _ => false,
    }
}

fn is_finite_override(value: &Value) -> bool {
    match value {
        Value::Float(value) => (*value as f32).is_finite(),
        Value::Vec3(value) => value.is_finite(),
        Value::Bool(_) => true,
        Value::Int(value) => i32::try_from(*value).is_ok(),
        _ => false,
    }
}

fn read_override(
    sample: &Value,
    parameters: &AnimationParameters,
    layout: &ParameterLayout,
    name: &str,
) -> Option<Value> {
    Some(match sample {
        Value::Float(_) => Value::from_f32(parameters.float(layout.float_index(name)?)),
        Value::Bool(_) => Value::Bool(parameters.bool_val(layout.bool_index(name)?)),
        Value::Int(_) => Value::Int(i64::from(parameters.int(layout.int_index(name)?))),
        Value::Vec3(_) => Value::Vec3(parameters.vec3(layout.vec3_index(name)?).to_script()),
        _ => return None,
    })
}

fn write_override(value: &Value, parameters: &mut AnimationParameters, layout: &ParameterLayout, name: &str) {
    match value {
        Value::Float(value) => {
            parameters.set_float(layout, name, *value as f32);
        }
        Value::Bool(value) => {
            parameters.set_bool(layout, name, *value);
        }
        Value::Int(value) => {
            if let Ok(value) = i32::try_from(*value) {
                parameters.set_int(layout, name, value);
            }
        }
        Value::Vec3(value) => {
            parameters.set_vec3(layout, name, value.to_glam());
        }
        _ => {}
    }
}

/// One parameter with owned values on it: what it held before them, then each
/// owner's value in write order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverriddenParameter {
    pub(crate) name: String,
    pub(crate) base: Value,
    pub(crate) entries: Vec<(PlaybackOwner, Value)>,
}

impl OverriddenParameter {
    fn top(&self) -> Option<&Value> {
        self.entries.last().map(|(_, value)| value)
    }
}

pub(crate) fn is_valid(overrides: &[OverriddenParameter]) -> bool {
    let total: usize = overrides.iter().map(|stack| stack.entries.len()).sum();
    total <= MAX_PARAMETER_OVERRIDES
        && overrides.iter().all(|stack| {
            !stack.entries.is_empty()
                && is_override_shape(stack.base.shape())
                && is_finite_override(&stack.base)
                && stack.entries.iter().all(|(owner, value)| {
                    *owner != PlaybackOwner::NONE && value.shape() == stack.base.shape() && is_finite_override(value)
                })
        })
}

/// Write a parameter on behalf of `owner` until [`release_owned_parameters`].
/// A later write by the same owner replaces its value. Returns `false` for no
/// owner, an unknown parameter or kind, a non-finite value, or when `overrides`
/// is already at [`MAX_PARAMETER_OVERRIDES`].
pub(crate) fn set_owned_parameter(
    overrides: &mut Vec<OverriddenParameter>,
    parameters: &mut AnimationParameters,
    layout: &ParameterLayout,
    owner: PlaybackOwner,
    name: &str,
    value: Value,
) -> bool {
    if owner == PlaybackOwner::NONE || !is_override_shape(value.shape()) || !is_finite_override(&value) {
        return false;
    }
    let Some(current) = read_override(&value, parameters, layout, name) else {
        return false;
    };
    let held = overrides
        .iter()
        .position(|stack| stack.name == name && stack.base.shape() == value.shape());
    let holds_entry = held.is_some_and(|index| {
        let stack = &overrides[index];
        stack.top().is_some_and(|top| same_value(top, &current))
            && stack.entries.iter().any(|(other, _)| *other == owner)
    });
    let total: usize = overrides.iter().map(|stack| stack.entries.len()).sum();
    if !holds_entry && total >= MAX_PARAMETER_OVERRIDES {
        return false;
    }
    let index = held.unwrap_or_else(|| {
        overrides.push(OverriddenParameter {
            name: name.to_owned(),
            base: current.clone(),
            entries: Vec::new(),
        });
        overrides.len() - 1
    });
    let stack = &mut overrides[index];
    if stack.top().is_some_and(|top| !same_value(top, &current)) {
        stack.base = current;
        stack.entries.clear();
    }
    stack.entries.retain(|(other, _)| *other != owner);
    stack.entries.push((owner, value.clone()));
    write_override(&value, parameters, layout, name);
    true
}

pub(crate) fn release_owned_parameters(
    overrides: &mut Vec<OverriddenParameter>,
    parameters: &mut AnimationParameters,
    layout: &ParameterLayout,
    owner: PlaybackOwner,
) {
    overrides.retain_mut(|stack| {
        let Some(position) = stack.entries.iter().position(|(other, _)| *other == owner) else {
            return true;
        };
        let current = read_override(&stack.base, parameters, layout, &stack.name);
        let unchanged = current
            .as_ref()
            .is_some_and(|current| stack.top().is_some_and(|top| same_value(top, current)));
        if !unchanged {
            return false;
        }
        let was_top = position + 1 == stack.entries.len();
        stack.entries.remove(position);
        if was_top {
            write_override(stack.top().unwrap_or(&stack.base), parameters, layout, &stack.name);
        }
        !stack.entries.is_empty()
    });
}
