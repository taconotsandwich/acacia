//! Derived node descriptor and codec for `ShadowCaster2D`.
//!
//! `shape` is a `Vec<Vec2>` serialized as a TOML array of `[x, y]` sub-arrays.
//! The field type uses `FieldType::Array { element: Box::new(FieldType::Vec2) }`
//! so the editor knows the element shape.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::field_error;
use acacia_node::{DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::Vec2;

use crate::components::ShadowCaster2D;

#[cfg(test)]
const SCHEMA_NAME: &str = "ShadowCaster2D";

/// The authored `Shape` array stored in the shadow caster's `Vec<Vec2>` field.
pub(crate) struct ShadowShapeKey;

impl DescriptorFieldGroup for ShadowShapeKey {
    type Value = Vec<Vec2>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Vec2),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let points = value
            .iter()
            .map(|point| {
                Value::Array(vec![
                    Value::Float(f64::from(point.x)),
                    Value::Float(f64::from(point.y)),
                ])
            })
            .collect();
        table.insert(field.to_string(), Value::Array(points));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Vec::new());
        };
        let points = value
            .as_array()
            .ok_or_else(|| field_error(component, field, "must be an array"))?;
        points
            .iter()
            .enumerate()
            .map(|(index, point)| decode_point(component, point, index))
            .collect()
    }
}

fn decode_point(component: &str, value: &Value, index: usize) -> Result<Vec2, NodeError> {
    let arr = value
        .as_array()
        .ok_or_else(|| NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("shape[{index}] must be an array of [x, y]"),
        })?;
    if arr.len() != 2 {
        return Err(NodeError::ComponentDeserialize {
            component: component.to_string(),
            message: format!("shape[{index}] must have exactly 2 elements"),
        });
    }
    let x = arr[0]
        .as_float()
        .or_else(|| arr[0].as_integer().map(|i| i as f64))
        .ok_or_else(|| field_error(component, "shape[x]", "must be a float"))? as f32;
    let y = arr[1]
        .as_float()
        .or_else(|| arr[1].as_integer().map(|i| i as f64))
        .ok_or_else(|| field_error(component, "shape[y]", "must be a float"))? as f32;
    Ok(Vec2::new(x, y))
}

pub fn register_shadow_caster2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(ShadowCaster2D::node_component_registration());
}

#[cfg(test)]
#[path = "../tests/node_descriptors/shadowcaster2d/mod.rs"]
mod tests;
