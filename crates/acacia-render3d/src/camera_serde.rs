//! The authored shape `Camera3D` needs that no single wire key can carry: a
//! projection that authors as a type tag plus the keys its variant uses. Its
//! clear colour uses the four-channel adapter both cameras share, in
//! `acacia-render`.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_node::node_component::group_key;
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};

use crate::camera3d::{Camera3D, ProjectionType};

/// A projection authors as a type tag plus the keys its variants carry.
///
/// The tag takes the field's own wire name with a `Type` suffix; the value keys
/// are named absolutely, because that is how the hand-written descriptor named
/// them. Two of them are lossy by design and always were: `Fov` is degrees on
/// the wire and radians in the component, and an orthographic frustum authors
/// as an aspect ratio and a height rather than as its six planes, so an
/// off-centre orthographic frustum does not survive a round trip.
impl DescriptorFieldGroup for ProjectionType {
    type Value = Self;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            desc::field_descriptor!(
                format!("{field}Type"),
                _display.to_string(),
                desc::enum_field_type!(vec!["Perspective".to_string(), "Orthographic".to_string()]),
            ),
            desc::field_descriptor!("Fov", "FOV", desc::FieldType::F32),
            desc::field_descriptor!("Aspect", "Aspect", desc::FieldType::F32),
            desc::field_descriptor!("OrthographicSize", "Orthographic Size", desc::FieldType::F32),
            desc::field_descriptor!("Near", "Near", desc::FieldType::F32),
            desc::field_descriptor!("Far", "Far", desc::FieldType::F32),
        ]
    }

    fn encode_group(value: &Self, field: &str, table: &mut Table) {
        match *value {
            Self::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => {
                table.insert("Fov".to_string(), fov_y.to_degrees().encode_field());
                table.insert("Aspect".to_string(), aspect.encode_field());
                table.insert("Near".to_string(), near.encode_field());
                table.insert("Far".to_string(), far.encode_field());
                table.insert(format!("{field}Type"), Value::String("Perspective".to_string()));
            }
            Self::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => {
                let height = (top - bottom).abs().max(1e-6);
                let width = (right - left).abs().max(1e-6);
                table.insert("Aspect".to_string(), (width / height).encode_field());
                table.insert("OrthographicSize".to_string(), height.encode_field());
                table.insert("Near".to_string(), near.encode_field());
                table.insert("Far".to_string(), far.encode_field());
                table.insert(format!("{field}Type"), Value::String("Orthographic".to_string()));
            }
        }
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self, NodeError> {
        let fov_degrees: f32 = group_key(component, "Fov", table, 60.0)?;
        let aspect: f32 = group_key(component, "Aspect", table, 16.0 / 9.0)?;
        let orthographic_size: f32 = group_key(component, "OrthographicSize", table, 20.0)?;
        let near: f32 = group_key(component, "Near", table, 0.1)?;
        let far: f32 = group_key(component, "Far", table, 1000.0)?;
        let aspect = if aspect.is_finite() && aspect > 1e-6 {
            aspect
        } else {
            16.0 / 9.0
        };

        let tag = format!("{field}Type");
        let kind: String = group_key(component, &tag, table, "Perspective".to_string())?;
        match kind.as_str() {
            "Orthographic" => {
                let height = if orthographic_size.is_finite() && orthographic_size > 1e-6 {
                    orthographic_size
                } else {
                    20.0
                };
                let width = height * aspect;
                Ok(Self::Orthographic {
                    left: -width * 0.5,
                    right: width * 0.5,
                    bottom: -height * 0.5,
                    top: height * 0.5,
                    near,
                    far,
                })
            }
            "Perspective" => Ok(Self::Perspective {
                fov_y: if fov_degrees > 1e-3 {
                    fov_degrees.to_radians()
                } else {
                    60.0f32.to_radians()
                },
                aspect,
                near,
                far,
            }),
            other => Err(acacia_node::node_component::field_error(
                component,
                &tag,
                format!("has invalid value '{other}'"),
            )),
        }
    }
}

/// Register the node descriptor and codecs for `Camera3D`.
///
/// Both are generated by `#[derive(NodeComponent)]` on the component itself;
/// this only hands the registration to the registry.
pub fn register_camera_descriptor(registry: &mut NodeComponentRegistry) {
    let registration = acacia_render::render_texture_asset::with_render_texture_asset::<Camera3D>(
        Camera3D::node_component_registration(),
        "TargetTexture",
    );
    registry.register_custom(acacia_node::node_component::with_optional_entity_ref::<Camera3D>(
        registration,
        "ZoneAnchor",
        |camera| camera.zone_anchor,
        |camera, anchor| camera.zone_anchor = anchor,
    ));
}

#[cfg(test)]
#[path = "tests/camera_serde/mod.rs"]
mod tests;
