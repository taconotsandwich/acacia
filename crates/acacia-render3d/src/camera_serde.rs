use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::camera3d::{Camera3D, Projection};
use acacia_render::camera::{CameraClearMode, CameraRenderType, CameraViewport};

#[cfg(any(feature = "authoring", test))]
fn clear_mode_to_str(mode: CameraClearMode) -> &'static str {
    match mode {
        CameraClearMode::Skybox => "Skybox",
        CameraClearMode::SolidColor => "SolidColor",
        CameraClearMode::DepthOnly => "DepthOnly",
        CameraClearMode::DontClear => "DontClear",
    }
}

fn clear_mode_from_str(value: &str) -> Option<CameraClearMode> {
    match value {
        "Skybox" => Some(CameraClearMode::Skybox),
        "SolidColor" => Some(CameraClearMode::SolidColor),
        "DepthOnly" => Some(CameraClearMode::DepthOnly),
        "DontClear" => Some(CameraClearMode::DontClear),
        _ => None,
    }
}

#[cfg(any(feature = "authoring", test))]
fn render_type_to_str(render_type: CameraRenderType) -> &'static str {
    match render_type {
        CameraRenderType::Base => "Base",
        CameraRenderType::Overlay => "Overlay",
    }
}

fn render_type_from_str(value: &str) -> Option<CameraRenderType> {
    match value {
        "Base" => Some(CameraRenderType::Base),
        "Overlay" => Some(CameraRenderType::Overlay),
        _ => None,
    }
}

fn field_error(name: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: "Camera3D".to_string(),
        message: format!("field '{name}' {}", message.into()),
    }
}

fn float_field(table: &acacia_binary::Table, name: &str, default: f32) -> Result<f32, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_float()
        .map(|value| value as f32)
        .ok_or_else(|| field_error(name, "must be a float"))
}

fn bool_field(table: &acacia_binary::Table, name: &str, default: bool) -> Result<bool, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_bool()
        .ok_or_else(|| field_error(name, "must be a boolean"))
}

fn int_field(
    table: &acacia_binary::Table,
    name: &str,
    default: i64,
    min: i64,
    max: i64,
) -> Result<i64, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let value = value
        .as_integer()
        .ok_or_else(|| field_error(name, "must be an integer"))?;
    if !(min..=max).contains(&value) {
        return Err(field_error(
            name,
            format!("must be between {min} and {max}"),
        ));
    }
    Ok(value)
}

fn string_field<'a>(
    table: &'a acacia_binary::Table,
    name: &str,
    default: &'a str,
) -> Result<&'a str, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    value
        .as_str()
        .ok_or_else(|| field_error(name, "must be a string"))
}

fn enum_field<T>(
    table: &acacia_binary::Table,
    name: &str,
    default: &'static str,
    parse: impl FnOnce(&str) -> Option<T>,
) -> Result<T, NodeError> {
    let value = string_field(table, name, default)?;
    parse(value).ok_or_else(|| field_error(name, format!("has invalid value '{value}'")))
}

pub fn register_camera_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Camera3D").is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Camera3D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(cam) = world.get_component::<Camera3D>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        match cam.projection {
            Projection::Perspective {
                fov_y,
                aspect,
                near,
                far,
            } => {
                table.insert(
                    "Fov".into(),
                    acacia_binary::Value::Float(fov_y.to_degrees() as f64),
                );
                table.insert("Aspect".into(), acacia_binary::Value::Float(aspect as f64));
                table.insert("Near".into(), acacia_binary::Value::Float(near as f64));
                table.insert("Far".into(), acacia_binary::Value::Float(far as f64));
                table.insert(
                    "ProjectionType".into(),
                    acacia_binary::Value::String("Perspective".into()),
                );
            }
            Projection::Orthographic {
                left,
                right,
                bottom,
                top,
                near,
                far,
            } => {
                let height = (top - bottom).abs().max(1e-6);
                let width = (right - left).abs().max(1e-6);
                table.insert(
                    "Aspect".into(),
                    acacia_binary::Value::Float((width / height) as f64),
                );
                table.insert(
                    "OrthographicSize".into(),
                    acacia_binary::Value::Float(height as f64),
                );
                table.insert("Near".into(), acacia_binary::Value::Float(near as f64));
                table.insert("Far".into(), acacia_binary::Value::Float(far as f64));
                table.insert(
                    "ProjectionType".into(),
                    acacia_binary::Value::String("Orthographic".into()),
                );
            }
        }
        table.insert(
            "Priority".into(),
            acacia_binary::Value::Integer(cam.priority as i64),
        );
        table.insert("Enabled".into(), acacia_binary::Value::Boolean(cam.enabled));
        table.insert(
            "ClearMode".into(),
            acacia_binary::Value::String(clear_mode_to_str(cam.clear_mode).into()),
        );
        table.insert(
            "RenderType".into(),
            acacia_binary::Value::String(render_type_to_str(cam.render_type).into()),
        );
        table.insert(
            "ClearColorR".into(),
            acacia_binary::Value::Float(cam.clear_color[0] as f64),
        );
        table.insert(
            "ClearColorG".into(),
            acacia_binary::Value::Float(cam.clear_color[1] as f64),
        );
        table.insert(
            "ClearColorB".into(),
            acacia_binary::Value::Float(cam.clear_color[2] as f64),
        );
        table.insert(
            "ClearColorA".into(),
            acacia_binary::Value::Float(cam.clear_color[3] as f64),
        );
        table.insert(
            "ViewportX".into(),
            acacia_binary::Value::Float(cam.viewport.x as f64),
        );
        table.insert(
            "ViewportY".into(),
            acacia_binary::Value::Float(cam.viewport.y as f64),
        );
        table.insert(
            "ViewportWidth".into(),
            acacia_binary::Value::Float(cam.viewport.width as f64),
        );
        table.insert(
            "ViewportHeight".into(),
            acacia_binary::Value::Float(cam.viewport.height as f64),
        );
        table.insert(
            "CullingMask".into(),
            acacia_binary::Value::Integer(cam.culling_mask as i64),
        );
        table.insert(
            "TargetTexture".into(),
            acacia_binary::Value::Integer(cam.target_texture as i64),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "Camera3D".to_string(),
                message: "expected value table".to_string(),
            })?;

        let fov_deg = float_field(table, "Fov", 60.0)?;
        let aspect = float_field(table, "Aspect", 16.0 / 9.0)?;
        let orthographic_size = float_field(table, "OrthographicSize", 20.0)?;
        let near = float_field(table, "Near", 0.1)?;
        let far = float_field(table, "Far", 1000.0)?;
        let priority = int_field(table, "Priority", 0, i32::MIN as i64, i32::MAX as i64)? as i32;
        let enabled = bool_field(table, "Enabled", true)?;
        let clear_mode = enum_field(table, "ClearMode", "Skybox", clear_mode_from_str)?;
        let render_type = enum_field(table, "RenderType", "Base", render_type_from_str)?;
        let clear_color = [
            float_field(table, "ClearColorR", 0.0)?,
            float_field(table, "ClearColorG", 0.0)?,
            float_field(table, "ClearColorB", 0.0)?,
            float_field(table, "ClearColorA", 1.0)?,
        ];
        let viewport = CameraViewport {
            x: float_field(table, "ViewportX", 0.0)?,
            y: float_field(table, "ViewportY", 0.0)?,
            width: float_field(table, "ViewportWidth", 1.0)?,
            height: float_field(table, "ViewportHeight", 1.0)?,
        }
        .sanitized();
        let culling_mask =
            int_field(table, "CullingMask", u32::MAX as i64, 0, u32::MAX as i64)? as u32;
        let target_texture = int_field(table, "TargetTexture", 0, 0, i64::MAX)? as u64;
        let proj_str = string_field(table, "ProjectionType", "Perspective")?;

        let projection = if proj_str == "Orthographic" {
            let height = if orthographic_size.is_finite() && orthographic_size > 1e-6 {
                orthographic_size
            } else {
                20.0
            };
            let aspect = if aspect.is_finite() && aspect > 1e-6 {
                aspect
            } else {
                16.0 / 9.0
            };
            let width = height * aspect;
            Projection::Orthographic {
                left: -width * 0.5,
                right: width * 0.5,
                bottom: -height * 0.5,
                top: height * 0.5,
                near,
                far,
            }
        } else if proj_str == "Perspective" {
            Projection::Perspective {
                fov_y: if fov_deg > 1e-3 {
                    (fov_deg as f32).to_radians()
                } else {
                    (60.0f32).to_radians()
                },
                aspect: if aspect.is_finite() && aspect > 1e-6 {
                    aspect
                } else {
                    16.0 / 9.0
                },
                near,
                far,
            }
        } else {
            return Err(field_error(
                "ProjectionType",
                format!("has invalid value '{proj_str}'"),
            ));
        };

        let cam = Camera3D {
            projection,
            priority,
            enabled,
            clear_mode,
            clear_color,
            render_type,
            viewport,
            culling_mask,
            target_texture,
        };
        world.add_component(entity, cam);
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let cam = Camera3D::default();
        let mut table = acacia_binary::Table::new();
        if let Projection::Perspective {
            fov_y,
            aspect,
            near,
            far,
        } = cam.projection
        {
            table.insert(
                "Fov".into(),
                acacia_binary::Value::Float(fov_y.to_degrees() as f64),
            );
            table.insert("Aspect".into(), acacia_binary::Value::Float(aspect as f64));
            table.insert("Near".into(), acacia_binary::Value::Float(near as f64));
            table.insert("Far".into(), acacia_binary::Value::Float(far as f64));
        }
        table.insert(
            "Priority".into(),
            acacia_binary::Value::Integer(cam.priority as i64),
        );
        table.insert("Enabled".into(), acacia_binary::Value::Boolean(cam.enabled));
        table.insert(
            "ProjectionType".into(),
            acacia_binary::Value::String("Perspective".into()),
        );
        table.insert(
            "ClearMode".into(),
            acacia_binary::Value::String(clear_mode_to_str(cam.clear_mode).into()),
        );
        table.insert(
            "RenderType".into(),
            acacia_binary::Value::String(render_type_to_str(cam.render_type).into()),
        );
        table.insert(
            "ClearColorR".into(),
            acacia_binary::Value::Float(cam.clear_color[0] as f64),
        );
        table.insert(
            "ClearColorG".into(),
            acacia_binary::Value::Float(cam.clear_color[1] as f64),
        );
        table.insert(
            "ClearColorB".into(),
            acacia_binary::Value::Float(cam.clear_color[2] as f64),
        );
        table.insert(
            "ClearColorA".into(),
            acacia_binary::Value::Float(cam.clear_color[3] as f64),
        );
        table.insert(
            "ViewportX".into(),
            acacia_binary::Value::Float(cam.viewport.x as f64),
        );
        table.insert(
            "ViewportY".into(),
            acacia_binary::Value::Float(cam.viewport.y as f64),
        );
        table.insert(
            "ViewportWidth".into(),
            acacia_binary::Value::Float(cam.viewport.width as f64),
        );
        table.insert(
            "ViewportHeight".into(),
            acacia_binary::Value::Float(cam.viewport.height as f64),
        );
        table.insert(
            "CullingMask".into(),
            acacia_binary::Value::Integer(cam.culling_mask as i64),
        );
        table.insert(
            "TargetTexture".into(),
            acacia_binary::Value::Integer(cam.target_texture as i64),
        );
        Ok(acacia_binary::Value::Table(table))
    }));

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.render3d.Camera3D").unwrap(),
        "Camera3D",
        "Camera3D",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires3D,
    );
    component_descriptor.fields.push(desc::field_descriptor!(
        "ProjectionType",
        "Projection",
        desc::enum_field_type!(vec!["Perspective".to_string(), "Orthographic".to_string(),]),
    ));
    component_descriptor
        .fields
        .push(desc::field_descriptor!("Fov", "FOV", desc::FieldType::F32,));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Aspect",
        "Aspect",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "OrthographicSize",
        "Orthographic Size",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Near",
        "Near",
        desc::FieldType::F32,
    ));
    component_descriptor
        .fields
        .push(desc::field_descriptor!("Far", "Far", desc::FieldType::F32,));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Enabled",
        "Enabled",
        desc::FieldType::Bool,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "Priority",
        "Priority",
        desc::FieldType::I32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ClearMode",
        "Clear Mode",
        desc::enum_field_type!(vec![
            "Skybox".to_string(),
            "SolidColor".to_string(),
            "DepthOnly".to_string(),
            "DontClear".to_string(),
        ]),
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "RenderType",
        "Render Type",
        desc::enum_field_type!(vec!["Base".to_string(), "Overlay".to_string()]),
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ClearColorR",
        "Clear Color R",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ClearColorG",
        "Clear Color G",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ClearColorB",
        "Clear Color B",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ClearColorA",
        "Clear Color A",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ViewportX",
        "Viewport X",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ViewportY",
        "Viewport Y",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ViewportWidth",
        "Viewport Width",
        desc::FieldType::F32,
    ));
    component_descriptor.fields.push(desc::field_descriptor!(
        "ViewportHeight",
        "Viewport Height",
        desc::FieldType::F32,
    ));
    component_descriptor
        .fields
        .push(culling_mask_field("CullingMask", "Culling Mask"));
    component_descriptor.fields.push(desc::field_descriptor!(
        "TargetTexture",
        "Target Texture",
        desc::FieldType::U64,
    ));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "Camera3D",
        component_descriptor,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

/// Mark a `U32` field as a 32-bit layer bitmask so the inspector renders the
/// layer-mask checklist (decoding authored layer names, and "All"/"None"
/// summaries) instead of a raw integer -- mirrors
/// `acacia_physics3d::node_descriptors::layer_mask_field`.
fn culling_mask_field(name: &'static str, _display_name: &'static str) -> desc::FieldDescriptor {
    let descriptor = desc::field_descriptor!(name, _display_name, desc::FieldType::U32);
    #[cfg(feature = "authoring")]
    let descriptor = {
        let mut descriptor = descriptor;
        descriptor
            .attributes
            .push(desc::FieldAttribute::marker("Flags"));
        descriptor
    };
    descriptor
}

#[cfg(test)]
mod tests;
