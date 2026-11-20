//! The authored keys of the room, portal, and surface components.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::{Quat, Vec3};

use crate::{
    AudioPortal, AudioRoom, AudioSurface, MultiPositionEmitter, MultiPositionMode, ReverbZoneBounds,
};

/// Register the node descriptor and codecs for `AudioRoom`.
pub fn register_audio_room_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioRoom::node_component_registration());
}

/// Register the node descriptor and codecs for `AudioPortal`.
pub fn register_audio_portal_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioPortal::node_component_registration());
}

/// Register the node descriptor and codecs for `AudioSurface`.
pub fn register_audio_surface_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioSurface::node_component_registration());
}

/// Register the node descriptor and codecs for `MultiPositionEmitter`.
pub fn register_multi_position_emitter_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(MultiPositionEmitter::node_component_registration());
}

/// A name that may be absent. An inspector clears a text field by emptying it,
/// so an empty string reads as absent.
pub struct OptionalName;

impl DescriptorFieldGroup for OptionalName {
    type Value = Option<String>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::String
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        if let Some(value) = value {
            table.insert(field.to_string(), Value::String(value.clone()));
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let value = group_key::<String>(component, field, table, String::new())?;
        Ok((!value.is_empty()).then_some(value))
    }
}

/// A sphere or a box, flattened into `{field}Shape` and the keys of that shape.
pub struct BoundsFields;

fn key(field: &str, suffix: &str) -> String {
    format!("{field}{suffix}")
}

fn floats<const N: usize>(values: [f32; N]) -> Value {
    Value::Array(values.map(|value| Value::Float(f64::from(value))).to_vec())
}

fn vector<const N: usize>(
    component: &str,
    key: &str,
    table: &Table,
    default: [f32; N],
) -> Result<[f32; N], NodeError> {
    let Some(value) = table.get(key) else {
        return Ok(default);
    };
    numbers(component, key, value)
}

fn numbers<const N: usize>(
    component: &str,
    key: &str,
    value: &Value,
) -> Result<[f32; N], NodeError> {
    let message = || field_error(component, key, format!("must hold {N} numbers"));
    let values = value
        .as_array()
        .filter(|values| values.len() == N)
        .ok_or_else(message)?;
    let mut result = [0.0; N];
    for (slot, value) in result.iter_mut().zip(values) {
        *slot = value.as_float().ok_or_else(message)? as f32;
    }
    Ok(result)
}

impl DescriptorFieldGroup for BoundsFields {
    type Value = ReverbZoneBounds;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        [
            (
                "Shape",
                desc::enum_field_type!(vec!["Sphere".to_string(), "Box".to_string()]),
            ),
            ("Center", desc::FieldType::Vec3),
            ("Radius", desc::FieldType::F32),
            ("HalfExtents", desc::FieldType::Vec3),
            ("Rotation", desc::FieldType::Quat),
        ]
        .into_iter()
        .map(|(suffix, ty)| {
            desc::field_descriptor!(key(field, suffix), format!("{_display} {suffix}"), ty)
        })
        .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let mut insert = |suffix: &str, value: Value| table.insert(key(field, suffix), value);
        match *value {
            ReverbZoneBounds::Sphere { center, radius } => {
                insert("Shape", Value::String("Sphere".to_string()));
                insert("Center", floats(center.to_array()));
                insert("Radius", Value::Float(f64::from(radius)));
            }
            ReverbZoneBounds::Box {
                center,
                half_extents,
                rotation,
            } => {
                insert("Shape", Value::String("Box".to_string()));
                insert("Center", floats(center.to_array()));
                insert("HalfExtents", floats(half_extents.to_array()));
                insert("Rotation", floats(rotation.to_array()));
            }
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let center = Vec3::from_array(vector(component, &key(field, "Center"), table, [0.0; 3])?);
        let shape_key = key(field, "Shape");
        match group_key::<String>(component, &shape_key, table, "Sphere".to_string())?.as_str() {
            "Sphere" => Ok(ReverbZoneBounds::Sphere {
                center,
                radius: group_key(component, &key(field, "Radius"), table, 10.0_f32)?,
            }),
            "Box" => Ok(ReverbZoneBounds::Box {
                center,
                half_extents: Vec3::from_array(vector(
                    component,
                    &key(field, "HalfExtents"),
                    table,
                    [5.0; 3],
                )?),
                rotation: Quat::from_array(vector(
                    component,
                    &key(field, "Rotation"),
                    table,
                    Quat::IDENTITY.to_array(),
                )?),
            }),
            _ => Err(field_error(component, &shape_key, "must be Sphere or Box")),
        }
    }
}

/// An emitter's positions, one list under one key. With no key an emitter sounds
/// from its entity, so a component just added is already valid.
pub struct EmitterPositions;

impl DescriptorFieldGroup for EmitterPositions {
    type Value = Vec<Vec3>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Vec3),
            }
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let positions = value
            .iter()
            .map(|position| floats(position.to_array()))
            .collect();
        table.insert(field.to_string(), Value::Array(positions));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(vec![Vec3::ZERO]);
        };
        let positions = value
            .as_array()
            .ok_or_else(|| field_error(component, field, "must hold a list of positions"))?;
        positions
            .iter()
            .map(|position| numbers(component, field, position).map(Vec3::from_array))
            .collect()
    }
}

impl DescriptorField for MultiPositionMode {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec!["SingleSource".to_string(), "MultiSource".to_string()])
    }

    fn descriptor_default() -> Self {
        Self::default()
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::SingleSource => "SingleSource",
                Self::MultiSource => "MultiSource",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        match value.as_str() {
            Some("SingleSource") => Ok(Self::SingleSource),
            Some("MultiSource") => Ok(Self::MultiSource),
            _ => Err(field_error(
                component,
                field,
                "must be SingleSource or MultiSource",
            )),
        }
    }
}

#[cfg(test)]
#[path = "../../tests/spatial/room_descriptors.rs"]
mod tests;
