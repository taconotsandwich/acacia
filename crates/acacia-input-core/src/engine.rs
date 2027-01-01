//! Cross-crate engine plumbing: how input values and kinds cross the C ABI
//! and how the editor names them.

use crate::types::{InputControlBindingKind, InputValue, InputValueKind, custom_value_type_id};

/// The number of a custom value kind in the C ABI.
const CUSTOM_KIND: u8 = 255;

/// An [`InputValue`] as the C ABI carries it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActionValueParts<'a> {
    /// The value's kind, as [`input_value_kind_number`] numbers it.
    pub value_type: u8,
    /// The numbers of a built-in value, or a custom value's actuation amount
    /// in the first.
    pub values: [f32; 7],
    pub custom_type_id: u64,
    pub custom_schema_hash: u64,
    pub custom_actuated: u8,
    pub payload: &'a [u8],
}

/// Splits `value` into the parts the C ABI carries.
pub fn action_value_parts(value: &InputValue) -> ActionValueParts<'_> {
    let builtin = |kind: InputValueKind, numbers: &[f32]| {
        let mut values = [0.0; 7];
        values[..numbers.len()].copy_from_slice(numbers);
        ActionValueParts {
            value_type: input_value_kind_number(&kind),
            values,
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload: &[],
        }
    };
    match value {
        InputValue::None => builtin(InputValueKind::None, &[]),
        InputValue::Button(value) => builtin(InputValueKind::Button, &[f32::from(u8::from(*value))]),
        InputValue::Axis(value) => builtin(InputValueKind::Axis, &[*value]),
        InputValue::Vector2(value) => builtin(InputValueKind::Vector2, &value.to_array()),
        InputValue::Vector3(value) => builtin(InputValueKind::Vector3, &value.to_array()),
        InputValue::Quaternion(value) => builtin(InputValueKind::Quaternion, &[value.x, value.y, value.z, value.w]),
        InputValue::Pose {
            position: p,
            rotation: r,
        } => builtin(InputValueKind::Pose, &[p.x, p.y, p.z, r.x, r.y, r.z, r.w]),
        InputValue::Custom {
            type_id,
            schema_hash,
            actuated,
            actuation_amount,
            bytes,
        } => ActionValueParts {
            value_type: CUSTOM_KIND,
            values: [*actuation_amount, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            custom_type_id: *type_id,
            custom_schema_hash: *schema_hash,
            custom_actuated: u8::from(*actuated),
            payload: bytes.as_slice(),
        },
    }
}

/// The number of `kind` in the C ABI; every custom kind is 255.
pub fn input_value_kind_number(kind: &InputValueKind) -> u8 {
    match kind {
        InputValueKind::None => 0,
        InputValueKind::Button => 1,
        InputValueKind::Axis => 2,
        InputValueKind::Vector2 => 3,
        InputValueKind::Vector3 => 4,
        InputValueKind::Quaternion => 5,
        InputValueKind::Pose => 6,
        InputValueKind::Custom(_) => CUSTOM_KIND,
    }
}

/// The id of a custom kind, the hash of its name; 0 for a built-in kind.
pub fn input_value_kind_type_id(kind: &InputValueKind) -> u64 {
    match kind {
        InputValueKind::Custom(name) => custom_value_type_id(name),
        _ => 0,
    }
}

/// The kind an input asset names `name`; a name of no built-in kind is a
/// custom one.
pub fn input_value_kind_from_editor_name(name: &str) -> InputValueKind {
    match name {
        "None" | "InputValue" => InputValueKind::None,
        "Button" => InputValueKind::Button,
        "Axis" => InputValueKind::Axis,
        "Vector2" => InputValueKind::Vector2,
        "Vector3" => InputValueKind::Vector3,
        "Quaternion" => InputValueKind::Quaternion,
        "Pose" => InputValueKind::Pose,
        other => InputValueKind::Custom(other.to_string()),
    }
}

/// The number of `kind` in the C ABI.
pub fn input_control_binding_kind_number(kind: InputControlBindingKind) -> u8 {
    match kind {
        InputControlBindingKind::None => 0,
        InputControlBindingKind::Button => 1,
        InputControlBindingKind::Axis => 2,
        InputControlBindingKind::Vector2 => 3,
    }
}

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
