//! The authored shapes the 2D lights need that the field's own type does not
//! carry: a colour that authors as three channels, a direction that authors as
//! two axes, a list of sort layers, and a cookie that authors as the id of a
//! texture asset.
//!
//! The lights share one module because they share the adapters and differ
//! only in the leaf keys their own field lists add. The 3D lights group
//! nothing and need no module like this one: their codec is serde's, and it
//! authors a colour on the one `color` key rather than fanning it out.

use acacia_api_desc as desc;
use acacia_app::SortLayer;
use acacia_binary::{Table, Value};
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts, texture_ref_parts};
use acacia_core::{AssetId, TextureRef, Vector2, Vector3};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};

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
    type Value = Vector3;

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
        Ok(Vector3::new(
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
    type Value = Vector2;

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
        Ok(Vector2::new(
            group_key(component, &format!("{field}X"), table, 0.0)?,
            group_key(component, &format!("{field}Y"), table, -1.0)?,
        ))
    }
}

/// Authored adapter for a 2D light's `TargetSortLayers` list.
///
/// An empty list (all sort layers lit) leaves the key out of the authored
/// table so existing scenes and default component tables stay unchanged.
pub(crate) struct TargetSortLayersField;

impl DescriptorFieldGroup for TargetSortLayersField {
    type Value = Vec<SortLayer>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::U8),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        if value.is_empty() {
            return;
        }
        let encoded = crate::engine::normalize_sort_layers(value.clone())
            .into_iter()
            .map(|layer| Value::Integer(i64::from(layer.index())))
            .collect();
        table.insert(field.to_string(), Value::Array(encoded));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(Vec::new());
        };
        let items = value
            .as_array()
            .ok_or_else(|| field_error(component, field, "must be an array"))?;
        let mut layers = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let raw = item
                .as_integer()
                .ok_or_else(|| field_error(component, &format!("{field}[{index}]"), "must be an integer in 0..=255"))?;
            let byte = u8::try_from(raw)
                .map_err(|_| field_error(component, &format!("{field}[{index}]"), "must be an integer in 0..=255"))?;
            layers.push(SortLayer::new(byte));
        }
        Ok(crate::engine::normalize_sort_layers(layers))
    }
}

/// The descriptor key of the texture asset type, which `acacia-image` owns.
/// This crate does not depend on it, so the key is spelled here.
const TEXTURE_ASSET_TYPE: &str = "acacia.image.texture";

/// A light's cookie authors as one key holding the id of a texture asset, so
/// the editor offers a texture picker and a node file counts the texture among
/// the assets it needs. Only an asset has an id a file can name: a cookie that
/// is a render texture asset, a runtime texture or a render texture saves as
/// the empty string, the same as no cookie. A missing key is no cookie, which
/// every file older than the key is.
pub struct LightCookieField;

impl DescriptorFieldGroup for LightCookieField {
    type Value = TextureRef;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field,
            _display,
            desc::FieldType::AssetRef {
                asset_type: Some(desc::DescriptorRef::new(
                    desc::DescriptorKey::new(TEXTURE_ASSET_TYPE).expect("the texture asset type is a descriptor key"),
                )),
            }
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let encoded = match texture_ref_parts(*value) {
            TextureRefParts::Texture(id) => id.encode_field(),
            _ => String::new().encode_field(),
        };
        table.insert(field.to_string(), encoded);
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(TextureRef::nil());
        };
        let id = AssetId::decode_field(component, field, value)?;
        Ok(if id == AssetId::NIL {
            TextureRef::nil()
        } else {
            texture_ref_from_parts(TextureRefParts::Texture(id))
        })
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
