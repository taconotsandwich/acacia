//! `NodeComponentDescriptor` registrations for the sort marker components
//! and `ParallaxLayer`.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::Vec2;

use crate::serde_helpers::{bool_field, float_field};
use crate::sort::{IsometricSort, ParallaxLayer, YSort};

pub fn register_ysort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(registry, "YSort", "acacia.sprite.YSort", "Y Sort", |w, e| {
        w.add_component(e, YSort);
        Ok(())
    });
}

pub fn register_isometric_sort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(
        registry,
        "IsometricSort",
        "acacia.sprite.IsometricSort",
        "Isometric Sort",
        |w, e| {
            w.add_component(e, IsometricSort);
            Ok(())
        },
    );
}

pub fn register_parallax_layer_descriptor(registry: &mut NodeComponentRegistry) {
    let schema_name = "ParallaxLayer";
    if registry.get_by_name(schema_name).is_some() {
        return;
    }
    let type_id = ComponentTypeId::of::<ParallaxLayer>();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let p = world.get_component::<ParallaxLayer>(entity)?;
        let mut t = toml::map::Map::new();
        t.insert("ScrollX".into(), toml::Value::Float(p.scroll_factor.x as f64));
        t.insert("ScrollY".into(), toml::Value::Float(p.scroll_factor.y as f64));
        t.insert("Repeat".into(), toml::Value::Boolean(p.repeat));
        Some(toml::Value::Table(t))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: schema_name.to_string(),
            message: "expected TOML table".to_string(),
        })?;
        let scroll_x = float_field(schema_name, t, "ScrollX", 1.0)?;
        let scroll_y = float_field(schema_name, t, "ScrollY", 1.0)?;
        let repeat = bool_field(schema_name, t, "Repeat", false)?;
        world.add_component(
            entity,
            ParallaxLayer {
                scroll_factor: Vec2::new(scroll_x, scroll_y),
                repeat,
            },
        );
        Ok(())
    });

    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = toml::map::Map::new();
        t.insert("ScrollX".into(), toml::Value::Float(1.0));
        t.insert("ScrollY".into(), toml::Value::Float(1.0));
        t.insert("Repeat".into(), toml::Value::Boolean(false));
        toml::Value::Table(t)
    }));

    let mut cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.sprite.ParallaxLayer").unwrap(),
        schema_name,
        "Parallax Layer",
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
    );
    cd.fields.push(desc::FieldDescriptor::new("ScrollX", "Scroll X", desc::FieldType::F32));
    cd.fields.push(desc::FieldDescriptor::new("ScrollY", "Scroll Y", desc::FieldType::F32));
    cd.fields.push(desc::FieldDescriptor::new("Repeat", "Repeat", desc::FieldType::Bool));

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        cd,
        type_id,
        serialize_fn,
        deserialize_fn,
        default_fn,
        Vec::new(),
    ));
}

fn register_marker(
    registry: &mut NodeComponentRegistry,
    schema_name: &'static str,
    descriptor_key: &'static str,
    display_name: &'static str,
    add_component: fn(&mut acacia_ecs::World, acacia_core::Entity) -> Result<(), NodeError>,
) {
    if registry.get_by_name(schema_name).is_some() {
        return;
    }
    let type_id_owner: fn() -> ComponentTypeId = match schema_name {
        "YSort" => || ComponentTypeId::of::<YSort>(),
        "IsometricSort" => || ComponentTypeId::of::<IsometricSort>(),
        _ => panic!("register_marker: unsupported schema name {}", schema_name),
    };
    let type_id = type_id_owner();

    let serialize_fn: acacia_node::SerializeFn = Arc::new(move |world, entity| {
        match schema_name {
            "YSort" => world.get_component::<YSort>(entity).map(|_| ()),
            "IsometricSort" => world.get_component::<IsometricSort>(entity).map(|_| ()),
            _ => None,
        }?;
        Some(toml::Value::Table(toml::map::Map::new()))
    });

    let deserialize_fn: acacia_node::DeserializeFn =
        Arc::new(move |world, entity, _value| add_component(world, entity));

    let default_fn: Option<acacia_node::DefaultFn> =
        Some(Arc::new(|| toml::Value::Table(toml::map::Map::new())));

    let cd = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new(descriptor_key).unwrap(),
        schema_name,
        display_name,
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
    );

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        schema_name,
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
    fn ysort_descriptor_round_trips_marker() {
        let mut world = World::new();
        world.register_component::<YSort>("YSort");
        let mut registry = NodeComponentRegistry::new();
        register_ysort_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(e, YSort);

        let d = registry.get_by_name("YSort").unwrap();
        let v = (d.serialize_fn)(&world, e).unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        assert!(world.get_component::<YSort>(loaded).is_some());
    }

    #[test]
    fn parallax_descriptor_round_trips() {
        let mut world = World::new();
        world.register_component::<ParallaxLayer>("ParallaxLayer");
        let mut registry = NodeComponentRegistry::new();
        register_parallax_layer_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(
            e,
            ParallaxLayer {
                scroll_factor: Vec2::new(0.5, 0.7),
                repeat: true,
            },
        );

        let d = registry.get_by_name("ParallaxLayer").unwrap();
        let v = (d.serialize_fn)(&world, e).unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let p = world.get_component::<ParallaxLayer>(loaded).unwrap();
        assert_eq!(p.scroll_factor, Vec2::new(0.5, 0.7));
        assert!(p.repeat);
    }
}
