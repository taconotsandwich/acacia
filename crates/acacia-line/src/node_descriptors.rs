//! Node descriptors and codecs of [`LineRenderer`] and [`TrailRenderer`], and
//! of the field types they author. A decoded component passes the checks a
//! script's write passes.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::field_error;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::Vec3;

use crate::engine::{
    check_line_set_end_width, check_line_set_positions, check_line_set_start_width, check_trail_set_end_width,
    check_trail_set_min_vertex_distance, check_trail_set_start_width, check_trail_set_time,
};
use crate::line_renderer::LineRenderer;
use crate::trail_renderer::TrailRenderer;
use crate::types::{LineAlignment, LineRendererError, TextureMode};

/// A line's points: one list of positions, empty when absent.
pub(crate) struct LinePointList;

impl DescriptorFieldGroup for LinePointList {
    type Value = Vec<Vec3>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Vec3),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let points = value
            .iter()
            .map(|point| Value::Array(point.to_array().iter().map(DescriptorField::encode_field).collect()))
            .collect();
        table.insert(field.to_string(), Value::Array(points));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Vec::new());
        };
        value
            .as_array()
            .ok_or_else(|| field_error(component, field, "must be a list of positions"))?
            .iter()
            .enumerate()
            .map(|(index, point)| decode_point(component, &format!("{field}[{index}]"), point))
            .collect()
    }
}

fn decode_point(component: &str, field: &str, value: &Value) -> Result<Vec3, NodeError> {
    let Some([x, y, z]) = value.as_array().map(Vec::as_slice) else {
        return Err(field_error(component, field, "must be a 3-element array"));
    };
    Ok(Vec3::new(
        f32::decode_field(component, field, x)?,
        f32::decode_field(component, field, y)?,
        f32::decode_field(component, field, z)?,
    ))
}

impl DescriptorField for LineAlignment {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec!["View".to_string(), "TransformZ".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::View => "View",
                Self::TransformZ => "TransformZ",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("View") => Ok(Self::View),
            Some("TransformZ") => Ok(Self::TransformZ),
            _ => Err(field_error(component, field, "must be View or TransformZ")),
        }
    }
}

impl DescriptorField for TextureMode {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Stretch".to_string(),
            "Tile".to_string(),
            "DistributePerSegment".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Stretch => "Stretch",
                Self::Tile => "Tile",
                Self::DistributePerSegment => "DistributePerSegment",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("Stretch") => Ok(Self::Stretch),
            Some("Tile") => Ok(Self::Tile),
            Some("DistributePerSegment") => Ok(Self::DistributePerSegment),
            _ => Err(field_error(
                component,
                field,
                "must be Stretch, Tile or DistributePerSegment",
            )),
        }
    }
}

/// The field a check refused, and why.
type Refusal = (&'static str, LineRendererError);

fn check_line(line: &LineRenderer) -> Result<(), Refusal> {
    check_line_set_positions(line, line.points.clone()).map_err(|error| ("Points", error))?;
    check_line_set_start_width(line, line.start_width).map_err(|error| ("StartWidth", error))?;
    check_line_set_end_width(line, line.end_width).map_err(|error| ("EndWidth", error))?;
    Ok(())
}

fn check_trail(trail: &TrailRenderer) -> Result<(), Refusal> {
    check_trail_set_time(trail, trail.time).map_err(|error| ("Time", error))?;
    check_trail_set_min_vertex_distance(trail, trail.min_vertex_distance)
        .map_err(|error| ("MinVertexDistance", error))?;
    check_trail_set_start_width(trail, trail.start_width).map_err(|error| ("StartWidth", error))?;
    check_trail_set_end_width(trail, trail.end_width).map_err(|error| ("EndWidth", error))?;
    Ok(())
}

/// Register the node descriptor and codecs of [`LineRenderer`].
pub fn register_line_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    register_checked(registry, LineRenderer::node_component_registration(), check_line);
}

/// Register the node descriptor and codecs of [`TrailRenderer`].
pub fn register_trail_renderer_descriptor(registry: &mut NodeComponentRegistry) {
    register_checked(registry, TrailRenderer::node_component_registration(), check_trail);
}

/// Register `registration` with a decoder that also runs `check`, so a node
/// file cannot give a component what its setters refuse.
fn register_checked<T: acacia_node::NodeComponent + acacia_ecs::Component>(
    registry: &mut NodeComponentRegistry,
    mut registration: acacia_node::NodeComponentDescriptor,
    check: fn(&T) -> Result<(), Refusal>,
) {
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        let component = T::decode_component(value)?;
        check(&component).map_err(|(field, error)| NodeError::ComponentDeserialize {
            component: T::COMPONENT_NAME.to_string(),
            message: format!("{field}: {error}"),
        })?;
        world.add_component(entity, component);
        Ok(())
    });
    registry.register_custom(registration);
}

#[cfg(test)]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
