//! `NodeComponentDescriptor` registration for `DirectionalLight2D`.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::{Vec2, Vec3};

use super::serde_helpers::{bool_field, float_field};
use crate::components::DirectionalLight2D;

const SCHEMA_NAME: &str = "DirectionalLight2D";
const DESCRIPTOR_KEY: &str = "acacia.render2d.DirectionalLight2D";

pub fn register_directionallight2d_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name(SCHEMA_NAME).is_some() {
        return;
    }

    let type_id = ComponentTypeId::of::<DirectionalLight2D>();

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(c) = world.get_component::<DirectionalLight2D>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert("Enabled".into(), acacia_binary::Value::Boolean(c.enabled));
        t.insert(
            "ColorR".into(),
            acacia_binary::Value::Float(c.color.x as f64),
        );
        t.insert(
            "ColorG".into(),
            acacia_binary::Value::Float(c.color.y as f64),
        );
        t.insert(
            "ColorB".into(),
            acacia_binary::Value::Float(c.color.z as f64),
        );
        t.insert(
            "Intensity".into(),
            acacia_binary::Value::Float(c.intensity as f64),
        );
        t.insert(
            "DirectionX".into(),
            acacia_binary::Value::Float(c.direction.x as f64),
        );
        t.insert(
            "DirectionY".into(),
            acacia_binary::Value::Float(c.direction.y as f64),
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
        let color = Vec3::new(
            float_field(SCHEMA_NAME, t, "ColorR", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorG", 1.0)?,
            float_field(SCHEMA_NAME, t, "ColorB", 1.0)?,
        );
        let intensity = float_field(SCHEMA_NAME, t, "Intensity", 1.0)?;
        let direction = Vec2::new(
            float_field(SCHEMA_NAME, t, "DirectionX", 0.0)?,
            float_field(SCHEMA_NAME, t, "DirectionY", -1.0)?,
        );
        let enabled = bool_field(SCHEMA_NAME, t, "Enabled", true)?;
        world.add_component(
            entity,
            DirectionalLight2D {
                enabled,
                color,
                intensity,
                direction,
            },
        );
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("Enabled".into(), acacia_binary::Value::Boolean(true));
        t.insert("ColorR".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorG".into(), acacia_binary::Value::Float(1.0));
        t.insert("ColorB".into(), acacia_binary::Value::Float(1.0));
        t.insert("Intensity".into(), acacia_binary::Value::Float(1.0));
        t.insert("DirectionX".into(), acacia_binary::Value::Float(0.0));
        t.insert("DirectionY".into(), acacia_binary::Value::Float(-1.0));
        Ok(acacia_binary::Value::Table(t))
    }));

    let mut cd = desc::component_descriptor!(
        desc::DescriptorKey::new(DESCRIPTOR_KEY).unwrap(),
        SCHEMA_NAME,
        SCHEMA_NAME,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );
    cd.fields.push(desc::field_descriptor!(
        "Enabled",
        "Enabled",
        desc::FieldType::Bool,
    ));
    cd.fields.push(desc::field_descriptor!(
        "ColorR",
        "Color R",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::field_descriptor!(
        "ColorG",
        "Color G",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::field_descriptor!(
        "ColorB",
        "Color B",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::field_descriptor!(
        "Intensity",
        "Intensity",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::field_descriptor!(
        "DirectionX",
        "Direction X",
        desc::FieldType::F32,
    ));
    cd.fields.push(desc::field_descriptor!(
        "DirectionY",
        "Direction Y",
        desc::FieldType::F32,
    ));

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

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;

    #[test]
    fn descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<DirectionalLight2D>("DirectionalLight2D");
        let mut registry = NodeComponentRegistry::new();
        register_directionallight2d_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(
            e,
            DirectionalLight2D {
                enabled: false,
                color: Vec3::new(0.8, 0.9, 1.0),
                intensity: 0.5,
                direction: Vec2::new(1.0, 0.0),
            },
        );

        let d = registry.get_by_name(SCHEMA_NAME).unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let c2 = world.get_component::<DirectionalLight2D>(loaded).unwrap();
        assert!(!c2.enabled);
        assert_eq!(c2.color, Vec3::new(0.8, 0.9, 1.0));
        assert_eq!(c2.intensity, 0.5);
        assert_eq!(c2.direction, Vec2::new(1.0, 0.0));
    }
}
