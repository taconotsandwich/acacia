//! Shared field-accessor helpers for 2D light component descriptors.
//!
//! Mirrors `crates/acacia-render2d/src/serde_helpers.rs` — duplicated here
//! because `acacia-render2d` depends on this crate, so the edge cannot run the
//! other way.

use acacia_node::NodeError;

pub fn field_error(component: &str, name: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: format!("field '{name}' {}", message.into()),
    }
}

pub fn float_field(
    component: &str,
    table: &acacia_binary::Table,
    name: &str,
    default: f32,
) -> Result<f32, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_float()
        .map(|v| v as f32)
        .or_else(|| value.as_integer().map(|i| i as f32))
        .ok_or_else(|| field_error(component, name, "must be a float"))
}

pub fn bool_field(
    component: &str,
    table: &acacia_binary::Table,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_bool()
        .ok_or_else(|| field_error(component, name, "must be a bool"))
}
