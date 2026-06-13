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
const DESCRIPTOR_KEY: &str = "acacia.sprite.Camera2D";

pub fn register_camera2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<Camera2D>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let c = world.get_component::<Camera2D>(entity)?;
        let mut t = toml::map::Map::new();
        t.insert("Zoom".into(), toml::Value::Float(c.zoom as f64));
        t.insert(
            "BackgroundR".into(),
            toml::Value::Float(c.background_color[0] as f64),
        );
        t.insert(
            "BackgroundG".into(),
            toml::Value::Float(c.background_color[1] as f64),
        );
        t.insert(
            "BackgroundB".into(),
            toml::Value::Float(c.background_color[2] as f64),
        );
        t.insert(
            "BackgroundA".into(),
            toml::Value::Float(c.background_color[3] as f64),
        );
        t.insert("Priority".into(), toml::Value::Integer(c.priority as i64));
        t.insert("Enabled".into(), toml::Value::Boolean(c.enabled));
        Some(toml::Value::Table(t))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: SCHEMA_NAME.to_string(),
                message: "expected TOML table".to_string(),
            })?;
        let zoom = float_field(SCHEMA_NAME, t, "Zoom", 1.0)?;
        let background_color = [
            float_field(SCHEMA_NAME, t, "BackgroundR", 0.0)?,
            float_field(SCHEMA_NAME, t, "BackgroundG", 0.0)?,
            float_field(SCHEMA_NAME, t, "BackgroundB", 0.0)?,
            float_field(SCHEMA_NAME, t, "BackgroundA", 1.0)?,
        ];
        let priority = int_field(
            SCHEMA_NAME,
            t,
            "Priority",
            0,
            i32::MIN as i64,
            i32::MAX as i64,
        )? as i32;
        let enabled = bool_field(SCHEMA_NAME, t, "Enabled", true)?;
        world.add_component(
            entity,
            Camera2D {
                zoom,
                background_color,
                priority,
                enabled,
            },
        );
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = toml::map::Map::new();
        t.insert("Zoom".into(), toml::Value::Float(1.0));
        t.insert("BackgroundR".into(), toml::Value::Float(0.0));
        t.insert("BackgroundG".into(), toml::Value::Float(0.0));
        t.insert("BackgroundB".into(), toml::Value::Float(0.0));
        t.insert("BackgroundA".into(), toml::Value::Float(1.0));
        t.insert("Priority".into(), toml::Value::Integer(0));
        t.insert("Enabled".into(), toml::Value::Boolean(true));
        toml::Value::Table(t)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        SCHEMA_NAME,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    cd.fields.push(desc::FieldDescriptor::new(
        "Zoom",
        "Zoom",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "BackgroundR",
        "Background R",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "BackgroundG",
        "Background G",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "BackgroundB",
        "Background B",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "BackgroundA",
        "Background A",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "Priority",
        "Priority",
        desc::FieldType::I32,
    ));
    cd.fields.push(desc::FieldDescriptor::new(
        "Enabled",
        "Enabled",
        desc::FieldType::Bool,
    ));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        SCHEMA_NAME,
        cd,
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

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
                priority: 7,
                enabled: false,
            },
        );

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn)(&world, e).unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let c2 = world.get_component::<Camera2D>(loaded).unwrap();
        assert_eq!(c2.zoom, 2.0);
        assert_eq!(c2.background_color, [0.1, 0.2, 0.3, 1.0]);
        assert_eq!(c2.priority, 7);
        assert!(!c2.enabled);
    }
}
