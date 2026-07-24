//! `NodeComponentDescriptor` registration for `Camera2D`.
//!
//! Closes the foundation gap (`Camera2D` is registered as a component but
//! had no descriptor for `.node` round-trip).

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

use crate::camera2d::Camera2D;
use crate::serde_helpers::{bool_field, float_field, int_field};

const SCHEMA_NAME: &str = "Camera2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.Camera2D";

#[cfg(any(feature = "authoring", test))]
fn clear_mode_to_str(mode: u8) -> &'static str {
    match mode {
        0 => "Skybox",
        1 => "SolidColor",
        2 => "DepthOnly",
        3 => "DontClear",
        _ => "SolidColor",
    }
}

fn clear_mode_from_str(value: &str) -> Option<u8> {
    match value {
        "Skybox" => Some(0),
        "SolidColor" => Some(1),
        "DepthOnly" => Some(2),
        "DontClear" => Some(3),
        _ => None,
    }
}

pub fn register_camera2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Camera2D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(c) = world.get_component::<Camera2D>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert("Zoom".into(), acacia_binary::Value::Float(c.zoom as f64));
        t.insert(
            "BackgroundR".into(),
            acacia_binary::Value::Float(c.background_color[0] as f64),
        );
        t.insert(
            "BackgroundG".into(),
            acacia_binary::Value::Float(c.background_color[1] as f64),
        );
        t.insert(
            "BackgroundB".into(),
            acacia_binary::Value::Float(c.background_color[2] as f64),
        );
        t.insert(
            "BackgroundA".into(),
            acacia_binary::Value::Float(c.background_color[3] as f64),
        );
        t.insert(
            "ViewportX".into(),
            acacia_binary::Value::Float(c.viewport[0] as f64),
        );
        t.insert(
            "ViewportY".into(),
            acacia_binary::Value::Float(c.viewport[1] as f64),
        );
        t.insert(
            "ViewportWidth".into(),
            acacia_binary::Value::Float(c.viewport[2] as f64),
        );
        t.insert(
            "ViewportHeight".into(),
            acacia_binary::Value::Float(c.viewport[3] as f64),
        );
        t.insert(
            "TargetTexture".into(),
            acacia_binary::Value::Integer(c.target_texture as i64),
        );
        t.insert(
            "CullingMask".into(),
            acacia_binary::Value::Integer(c.culling_mask as i64),
        );
        t.insert(
            "Priority".into(),
            acacia_binary::Value::Integer(c.priority as i64),
        );
        t.insert("Enabled".into(), acacia_binary::Value::Boolean(c.enabled));
        t.insert(
            "ClearMode".into(),
            acacia_binary::Value::String(clear_mode_to_str(c.clear_mode).into()),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected value table".to_string(),
            })?;
        let zoom = float_field(SCHEMA_NAME, t, "Zoom", 1.0)?;
        let background_color = [
            float_field(SCHEMA_NAME, t, "BackgroundR", 0.0)?,
            float_field(SCHEMA_NAME, t, "BackgroundG", 0.0)?,
            float_field(SCHEMA_NAME, t, "BackgroundB", 0.0)?,
            float_field(SCHEMA_NAME, t, "BackgroundA", 1.0)?,
        ];
        let viewport = [
            float_field(SCHEMA_NAME, t, "ViewportX", 0.0)?,
            float_field(SCHEMA_NAME, t, "ViewportY", 0.0)?,
            float_field(SCHEMA_NAME, t, "ViewportWidth", 1.0)?,
            float_field(SCHEMA_NAME, t, "ViewportHeight", 1.0)?,
        ];
        let target_texture = int_field(SCHEMA_NAME, t, "TargetTexture", 0, 0, i64::MAX)? as u64;
        let culling_mask = int_field(
            SCHEMA_NAME,
            t,
            "CullingMask",
            u32::MAX as i64,
            0,
            u32::MAX as i64,
        )? as u32;
        let priority = int_field(
            SCHEMA_NAME,
            t,
            "Priority",
            0,
            i32::MIN as i64,
            i32::MAX as i64,
        )? as i32;
        let enabled = bool_field(SCHEMA_NAME, t, "Enabled", true)?;
        let clear_mode = t
            .get("ClearMode")
            .and_then(|value| value.as_str())
            .and_then(clear_mode_from_str)
            .unwrap_or(1);
        world.add_component(
            entity,
            Camera2D {
                zoom,
                background_color,
                viewport,
                target_texture,
                culling_mask,
                priority,
                enabled,
                clear_mode,
            },
        );
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("Zoom".into(), acacia_binary::Value::Float(1.0));
        t.insert("BackgroundR".into(), acacia_binary::Value::Float(0.0));
        t.insert("BackgroundG".into(), acacia_binary::Value::Float(0.0));
        t.insert("BackgroundB".into(), acacia_binary::Value::Float(0.0));
        t.insert("BackgroundA".into(), acacia_binary::Value::Float(1.0));
        t.insert("ViewportX".into(), acacia_binary::Value::Float(0.0));
        t.insert("ViewportY".into(), acacia_binary::Value::Float(0.0));
        t.insert("ViewportWidth".into(), acacia_binary::Value::Float(1.0));
        t.insert("ViewportHeight".into(), acacia_binary::Value::Float(1.0));
        t.insert("TargetTexture".into(), acacia_binary::Value::Integer(0));
        t.insert(
            "CullingMask".into(),
            acacia_binary::Value::Integer(u32::MAX as i64),
        );
        t.insert("Priority".into(), acacia_binary::Value::Integer(0));
        t.insert("Enabled".into(), acacia_binary::Value::Boolean(true));
        t.insert(
            "ClearMode".into(),
            acacia_binary::Value::String("SolidColor".into()),
        );
        Ok(acacia_binary::Value::Table(t))
    }));

    let cd = {
        let mut cd = desc::component_descriptor!(
            desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
            SCHEMA_NAME,
            SCHEMA_NAME,
            desc::ComponentCategory::Rendering,
            desc::ComponentClassification::authoring(),
            desc::ComponentDimension::Requires2D,
        );
        cd.fields.push(desc::field_descriptor!(
            "Zoom",
            "Zoom",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "BackgroundR",
            "Background R",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "BackgroundG",
            "Background G",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "BackgroundB",
            "Background B",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "BackgroundA",
            "Background A",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ViewportX",
            "Viewport X",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ViewportY",
            "Viewport Y",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ViewportWidth",
            "Viewport Width",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ViewportHeight",
            "Viewport Height",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "TargetTexture",
            "Target Texture",
            desc::FieldType::U64,
        ));
        cd.fields
            .push(culling_mask_field("CullingMask", "Culling Mask"));
        cd.fields.push(desc::field_descriptor!(
            "Priority",
            "Priority",
            desc::FieldType::I32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "Enabled",
            "Enabled",
            desc::FieldType::Bool,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ClearMode",
            "Clear Mode",
            desc::enum_field_type!(vec![
                "Skybox".to_string(),
                "SolidColor".to_string(),
                "DepthOnly".to_string(),
                "DontClear".to_string(),
            ]),
        ));
        cd
    };

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        cd,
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
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    #[cfg(feature = "authoring")]
    fn culling_mask_field_carries_flags_marker() {
        let mut registry = NodeComponentRegistry::new();
        register_camera2d_descriptor(&mut registry);

        let descriptor = registry.get_by_name(SCHEMA_NAME).unwrap();
        let field = descriptor
            .component_descriptor
            .fields
            .iter()
            .find(|field| field.name == "CullingMask")
            .expect("CullingMask field descriptor");

        assert_eq!(field.ty, desc::FieldType::U32);
        assert!(
            field
                .attributes
                .iter()
                .any(|attribute| attribute.name == "Flags"),
            "CullingMask must carry the Flags marker so the inspector decodes it \
             as a layer mask instead of a raw u32"
        );
    }

    #[test]
    fn descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        let mut registry = NodeComponentRegistry::new();
        register_camera2d_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(
            e,
            Camera2D {
                zoom: 2.0,
                background_color: [0.1, 0.2, 0.3, 1.0],
                viewport: [0.25, 0.0, 0.5, 1.0],
                target_texture: 9,
                culling_mask: 0xff,
                priority: 7,
                enabled: false,
                clear_mode: 3,
            },
        );

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let c2 = world.get_component::<Camera2D>(loaded).unwrap();
        assert_eq!(c2.zoom, 2.0);
        assert_eq!(c2.background_color, [0.1, 0.2, 0.3, 1.0]);
        assert_eq!(c2.viewport, [0.25, 0.0, 0.5, 1.0]);
        assert_eq!(c2.target_texture, 9);
        assert_eq!(c2.culling_mask, 0xff);
        assert_eq!(c2.priority, 7);
        assert!(!c2.enabled);
        assert_eq!(c2.clear_mode, 3);
    }
}
