//! The two authored shapes `Camera2D` needs that its own field types cannot
//! carry: a viewport that authors as four scalars, and a clear mode that
//! authors as a name rather than as the byte the component stores. Its
//! background colour uses the four-channel adapter both cameras share, in
//! `acacia-render`.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::{field_error, group_key};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use acacia_render::camera::CameraClearMode;

use crate::camera2d::{
    Camera2D, DEFAULT_REFERENCE_HEIGHT, DEFAULT_REFERENCE_WIDTH, PixelFramingMode, PixelScalingMode, PixelSnapMode,
    PixelUpscaleFilter, UNSET_RAW, clear_mode_from_raw, clear_mode_to_raw, framing_mode_from_raw, framing_mode_to_raw,
    pixel_snap_mode_from_raw, pixel_snap_mode_to_raw, scaling_mode_from_raw, scaling_mode_to_raw,
    upscale_filter_from_raw, upscale_filter_to_raw,
};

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

impl DescriptorField for PixelScalingMode {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Free".to_string(),
            "PixelPerfectViewport".to_string(),
            "PixelPerfectDirect".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::Free
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Free => "Free",
                Self::PixelPerfectViewport => "PixelPerfectViewport",
                Self::PixelPerfectDirect => "PixelPerfectDirect",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Free" => Ok(Self::Free),
            "PixelPerfectViewport" => Ok(Self::PixelPerfectViewport),
            "PixelPerfectDirect" => Ok(Self::PixelPerfectDirect),
            other => Err(field_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}

impl DescriptorField for PixelFramingMode {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Letterbox".to_string(),
            "Expand".to_string(),
            "Crop".to_string(),
            "Stretch".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::Letterbox
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Letterbox => "Letterbox",
                Self::Expand => "Expand",
                Self::Crop => "Crop",
                Self::Stretch => "Stretch",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Letterbox" => Ok(Self::Letterbox),
            "Expand" => Ok(Self::Expand),
            "Crop" => Ok(Self::Crop),
            "Stretch" => Ok(Self::Stretch),
            other => Err(field_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}

impl DescriptorField for PixelSnapMode {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec!["None".to_string(), "Transform".to_string(), "Vertex".to_string(),])
    }

    fn descriptor_default() -> Self {
        Self::None
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::None => "None",
                Self::Transform => "Transform",
                Self::Vertex => "Vertex",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "None" => Ok(Self::None),
            "Transform" => Ok(Self::Transform),
            "Vertex" => Ok(Self::Vertex),
            other => Err(field_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}

impl DescriptorField for PixelUpscaleFilter {
    fn descriptor_field_type() -> desc::FieldType {
        desc::enum_field_type!(vec![
            "Nearest".to_string(),
            "SharpBilinear".to_string(),
            "Linear".to_string(),
        ])
    }

    fn descriptor_default() -> Self {
        Self::Nearest
    }

    fn encode_field(&self) -> Value {
        Value::String(
            match self {
                Self::Nearest => "Nearest",
                Self::SharpBilinear => "SharpBilinear",
                Self::Linear => "Linear",
            }
            .to_string(),
        )
    }

    fn decode_field(component: &str, field: &str, value: &Value) -> Result<Self, NodeError> {
        let Some(text) = value.as_str() else {
            return Err(field_error(component, field, "must be a string"));
        };
        match text {
            "Nearest" => Ok(Self::Nearest),
            "SharpBilinear" => Ok(Self::SharpBilinear),
            "Linear" => Ok(Self::Linear),
            other => Err(field_error(component, field, format!("has invalid value '{other}'"))),
        }
    }
}

/// Authored key adapter for [`Camera2D::scaling_mode`].
pub struct ScalingModeKey;

impl DescriptorFieldGroup for ScalingModeKey {
    type Value = u8;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            PixelScalingMode::descriptor_field_type(),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), scaling_mode_from_raw(*value).encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let mode = match table.get(field) {
            Some(value) => PixelScalingMode::decode_field(component, field, value)?,
            None => PixelScalingMode::Free,
        };
        Ok(scaling_mode_to_raw(mode))
    }
}

/// Authored width and height keys for [`Camera2D::reference_resolution`].
pub struct ReferenceResolutionKeys;

impl DescriptorFieldGroup for ReferenceResolutionKeys {
    type Value = [u32; 2];

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        ["Width", "Height"]
            .into_iter()
            .map(|axis| {
                desc::field_descriptor!(
                    format!("{field}{axis}"),
                    format!("{_display} {axis}"),
                    desc::FieldType::U32,
                )
            })
            .collect()
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        for (axis, component) in ["Width", "Height"].into_iter().zip(value) {
            table.insert(format!("{field}{axis}"), component.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let width_key = format!("{field}Width");
        let height_key = format!("{field}Height");
        let width: u32 = group_key(component, &width_key, table, DEFAULT_REFERENCE_WIDTH)?;
        let height: u32 = group_key(component, &height_key, table, DEFAULT_REFERENCE_HEIGHT)?;
        if width == 0 {
            return Err(field_error(component, &width_key, "must be greater than zero"));
        }
        if height == 0 {
            return Err(field_error(component, &height_key, "must be greater than zero"));
        }
        Ok([width, height])
    }
}

/// Authored key adapter for [`Camera2D::framing_mode`].
pub struct FramingModeKey;

impl DescriptorFieldGroup for FramingModeKey {
    type Value = u8;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            PixelFramingMode::descriptor_field_type(),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), framing_mode_from_raw(*value).encode_field());
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let mode = match table.get(field) {
            Some(value) => PixelFramingMode::decode_field(component, field, value)?,
            None => PixelFramingMode::Letterbox,
        };
        Ok(framing_mode_to_raw(mode))
    }
}

/// Authored key adapter for [`Camera2D::pixel_snap_mode`].
///
/// An unset override (`None`) omits the key from the authored table, and a
/// missing key decodes back to `None`. An explicit string such as `"None"`
/// remains an override; empty strings are rejected.
pub struct PixelSnapModeKey;

impl DescriptorFieldGroup for PixelSnapModeKey {
    type Value = u8;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            PixelSnapMode::descriptor_field_type(),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        if let Some(mode) = pixel_snap_mode_from_raw(*value) {
            table.insert(field.to_string(), mode.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        match table.get(field) {
            Some(value) => Ok(pixel_snap_mode_to_raw(Some(PixelSnapMode::decode_field(
                component, field, value,
            )?))),
            None => Ok(UNSET_RAW),
        }
    }
}

/// Authored key adapter for [`Camera2D::upscale_filter`].
///
/// An unset override (`None`) omits the key from the authored table, and a
/// missing key decodes back to `None`. An explicit string such as `"Nearest"`
/// remains an override; empty strings are rejected.
pub struct UpscaleFilterKey;

impl DescriptorFieldGroup for UpscaleFilterKey {
    type Value = u8;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            PixelUpscaleFilter::descriptor_field_type(),
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        if let Some(filter) = upscale_filter_from_raw(*value) {
            table.insert(field.to_string(), filter.encode_field());
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        match table.get(field) {
            Some(value) => Ok(upscale_filter_to_raw(Some(PixelUpscaleFilter::decode_field(
                component, field, value,
            )?))),
            None => Ok(UNSET_RAW),
        }
    }
}

/// Register the node descriptor and codecs for `Camera2D`.
///
/// `#[derive(NodeComponent)]` on the component builds the registration from its
/// field list; this only hands it to the registry.
pub fn register_camera_2d_descriptor(registry: &mut NodeComponentRegistry) {
    let registration = acacia_render::render_texture_asset::with_render_texture_asset::<Camera2D>(
        Camera2D::node_component_registration(),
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
