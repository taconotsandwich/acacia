//! The two authored shapes the 2D lights need that no single wire key carries:
//! a colour that authors as three channels and a direction that authors as two
//! axes.
//!
//! All three lights share one module because they share both adapters and
//! differ only in the leaf keys their own field lists add. The 3D lights group
//! nothing and need no module like this one: their codec is serde's, and it
//! authors a colour on the one `color` key rather than fanning it out.

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use glam::{Vec2, Vec3};

use crate::components::{AmbientLight, DirectionalLight2D, PointLight2D, SpotLight2D};

/// A light colour authors as three scalars suffixed `R`, `G` and `B`, each
/// defaulting to one. The default is white rather than the channel type's own
/// zero because a table that carries none of the keys must still describe a
/// light that emits; black would switch the light off instead.
///
/// All three 2D lights fan their colour out identically, so one adapter serves
/// them. It stays separate from the camera's clear colour, which is `[f32; 4]`
/// and defaults to opaque black.
pub struct LightColorKeys;

impl DescriptorFieldGroup for LightColorKeys {
    type Value = Vec3;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["R", "G", "B"]
            .into_iter()
            .map(|channel| {
                desc::field_descriptor!(
                    format!("{field}{channel}"),
                    format!("{_display} {channel}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (channel, component) in ["R", "G", "B"].into_iter().zip(value.to_array()) {
            table.insert(format!("{field}{channel}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vec3::new(
            group_key(component, &format!("{field}R"), table, 1.0)?,
            group_key(component, &format!("{field}G"), table, 1.0)?,
            group_key(component, &format!("{field}B"), table, 1.0)?,
        ))
    }
}

/// A directional light's travel direction authors as two scalars suffixed `X`
/// and `Y`. The missing-key default is straight down, which is the direction
/// the component's own `Default` uses, so a table carrying neither key still
/// describes a light that reaches the scene.
pub struct LightDirectionKeys;

impl DescriptorFieldGroup for LightDirectionKeys {
    type Value = Vec2;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Y"]
            .into_iter()
            .map(|axis| {
                desc::field_descriptor!(
                    format!("{field}{axis}"),
                    format!("{_display} {axis}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (axis, component) in ["X", "Y"].into_iter().zip(value.to_array()) {
            table.insert(format!("{field}{axis}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok(Vec2::new(
            group_key(component, &format!("{field}X"), table, 0.0)?,
            group_key(component, &format!("{field}Y"), table, -1.0)?,
        ))
    }
}

/// Register the node descriptor and codecs for `AmbientLight`.
///
/// All three registrars only hand the derived registration to the registry;
/// `#[derive(NodeComponent)]` on the component builds it from the field list.
pub fn register_ambient_light_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AmbientLight::node_component_registration());
}

/// Register the node descriptor and codecs for `DirectionalLight2D`.
pub fn register_directional_light_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(DirectionalLight2D::node_component_registration());
}

/// Register the node descriptor and codecs for `PointLight2D`.
pub fn register_point_light_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(PointLight2D::node_component_registration());
}

/// Register the node descriptor and codecs for `SpotLight2D`.
pub fn register_spot_light_2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(SpotLight2D::node_component_registration());
}

#[cfg(test)]
#[path = "../tests/node_descriptors/lights/mod.rs"]
mod tests;
