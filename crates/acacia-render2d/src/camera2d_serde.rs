//! The two authored shapes `Camera2D` needs that its own field types cannot
//! carry: a viewport that authors as four scalars, and a clear mode that
//! authors as a name rather than as the byte the component stores. Its
//! background colour uses the four-channel adapter both cameras share, in
//! `acacia-render`.

use acacia_api_desc as desc;
use acacia_binary::Table;
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use acacia_render::camera::CameraClearMode;

use crate::camera2d::{Camera2D, clear_mode_from_raw, clear_mode_to_raw};

/// The 2D camera's viewport authors as four scalars suffixed `X`, `Y`, `Width`
/// and `Height`, defaulting to the whole target.
///
/// It is a separate adapter from `acacia_render::CameraViewport`'s own fan-out,
/// which spells the same four suffixes and the same defaults: that one clamps
/// the assembled rectangle on the way in, and this camera keeps the authored
/// rectangle verbatim and sanitizes it where it is read, in
/// [`Camera2D::viewport`].
pub struct ViewportRectKeys;

impl DescriptorFieldGroup for ViewportRectKeys {
    type Value = [f32; 4];

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["X", "Y", "Width", "Height"]
            .into_iter()
            .map(|edge| {
                desc::field_descriptor!(
                    format!("{field}{edge}"),
                    format!("{_display} {edge}"),
                    desc::FieldType::F32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (edge, component) in ["X", "Y", "Width", "Height"].into_iter().zip(value) {
            table.insert(format!("{field}{edge}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        Ok([
            group_key(component, &format!("{field}X"), table, 0.0)?,
            group_key(component, &format!("{field}Y"), table, 0.0)?,
            group_key(component, &format!("{field}Width"), table, 1.0)?,
            group_key(component, &format!("{field}Height"), table, 1.0)?,
        ])
    }
}

/// The clear mode occupies a single key, but not the one `u8`'s own conversion
/// would give it: the byte authors as one of the mode names, not as a number.
/// A group is what owns a key whose authored form the field's type does not
/// describe, so the byte gets one of those rather than a leaf conversion it
/// cannot have.
///
/// An absent key, a value that is not a string and an unknown mode name all
/// read as `SolidColor`. That is the leniency the hand-written decoder had, and
/// keeping it means a node file naming a mode this build does not know still
/// loads instead of failing the whole component.
pub struct ClearModeKey;

impl DescriptorFieldGroup for ClearModeKey {
    type Value = u8;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            CameraClearMode::descriptor_field_type(),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), clear_mode_from_raw(*value).encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let mode = table
            .get(field)
            .and_then(|value| CameraClearMode::decode_field(component, field, value).ok())
            .unwrap_or(CameraClearMode::SolidColor);
        Ok(clear_mode_to_raw(mode))
    }
}

/// Register the node descriptor and codecs for `Camera2D`.
///
/// `#[derive(NodeComponent)]` on the component builds the registration from its
/// field list; this only hands it to the registry.
pub fn register_camera_2d_descriptor(registry: &mut NodeComponentRegistry) {
    let registration = acacia_render::render_texture_asset::with_render_texture_asset::<Camera2D>(
        Camera2D::node_component_registration(),
        "TargetTexture",
    );
    registry.register_custom(acacia_node::node_component::with_optional_entity_ref::<Camera2D>(
        registration,
        "ZoneAnchor",
        |camera| camera.zone_anchor,
        |camera, anchor| camera.zone_anchor = anchor,
    ));
}

#[cfg(test)]
#[path = "tests/camera2d_serde/mod.rs"]
mod tests;
