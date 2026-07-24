//! `NodeComponentDescriptor` registrations for the sort marker components
//! and `ParallaxLayer`.

use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::ComponentTypeId;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};
use glam::Vec2;

use crate::serde_helpers::float_field;
use crate::sort::{IsometricSort, ParallaxLayer, YSort};

pub fn register_ysort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(registry, "YSort", "acacia.render2d.YSort", |w, e| {
        w.add_component(e, YSort);
        Ok(())
    });
}

pub fn register_isometric_sort_descriptor(registry: &mut NodeComponentRegistry) {
    register_marker(
        registry,
        "IsometricSort",
        "acacia.render2d.IsometricSort",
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

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(p) = world.get_component::<ParallaxLayer>(entity) else {
            return Ok(None);
        };
        let mut t = acacia_binary::Table::new();
        t.insert(
            "ScrollX".into(),
            acacia_binary::Value::Float(p.scroll_factor.x as f64),
        );
        t.insert(
            "ScrollY".into(),
            acacia_binary::Value::Float(p.scroll_factor.y as f64),
        );
        Ok(Some(acacia_binary::Value::Table(t)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(|world, entity, value| {
        let t = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: schema_name.to_string(),
                message: "expected value table".to_string(),
            })?;
        let scroll_x = float_field(schema_name, t, "ScrollX", 1.0)?;
        let scroll_y = float_field(schema_name, t, "ScrollY", 1.0)?;
        world.add_component(
            entity,
            ParallaxLayer {
                scroll_factor: Vec2::new(scroll_x, scroll_y),
            },
        );
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut t = acacia_binary::Table::new();
        t.insert("ScrollX".into(), acacia_binary::Value::Float(1.0));
        t.insert("ScrollY".into(), acacia_binary::Value::Float(1.0));
        Ok(acacia_binary::Value::Table(t))
    }));

    let cd = {
        let mut cd = desc::component_descriptor!(
            desc::DescriptorKey::new("acacia.render2d.ParallaxLayer").unwrap(),
            schema_name,
            "Parallax Layer",
            desc::ComponentCategory::Rendering,
            desc::ComponentClassification::authoring(),
            desc::ComponentDimension::Requires2D,
        );
        cd.fields.push(desc::field_descriptor!(
            "ScrollX",
            "Scroll X",
            desc::FieldType::F32,
        ));
        cd.fields.push(desc::field_descriptor!(
            "ScrollY",
            "Scroll Y",
            desc::FieldType::F32,
        ));
        cd
    };

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
        cd,
        type_id,
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

fn register_marker(
    registry: &mut NodeComponentRegistry,
    schema_name: &'static str,
    descriptor_key: &'static str,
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

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(move |world, entity| {
        let present = match schema_name {
            "YSort" => world.get_component::<YSort>(entity).map(|_| ()),
            "IsometricSort" => world.get_component::<IsometricSort>(entity).map(|_| ()),
            _ => None,
        };
        if present.is_none() {
            return Ok(None);
        }
        Ok(Some(acacia_binary::Value::Table(
            acacia_binary::Table::new(),
        )))
    });

    let deserialize_fn: acacia_node::DeserializeFn =
        Arc::new(move |world, entity, _value| add_component(world, entity));

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        Ok(acacia_binary::Value::Table(acacia_binary::Table::new()))
    }));

    let cd = desc::component_descriptor!(
        desc::DescriptorKey::new(descriptor_key).unwrap(),
        schema_name,
        match schema_name {
            "YSort" => "Y Sort",
            "IsometricSort" => "Isometric Sort",
            _ => schema_name,
        },
        desc::ComponentCategory::Rendering,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Requires2D,
    );

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        schema_name,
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
    fn ysort_descriptor_round_trips_marker() {
        let mut world = World::new();
        world.register_component::<YSort>("YSort");
        let mut registry = NodeComponentRegistry::new();
        register_ysort_descriptor(&mut registry);

        let e = world.spawn();
        world.add_component(e, YSort);

        let d = registry.get_by_name("YSort").unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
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
            },
        );

        let d = registry.get_by_name("ParallaxLayer").unwrap();
        let v = (d.serialize_fn.as_ref().unwrap())(&world, e)
            .unwrap()
            .unwrap();
        let loaded = world.spawn();
        (d.deserialize_fn)(&mut world, loaded, &v).unwrap();

        let p = world.get_component::<ParallaxLayer>(loaded).unwrap();
        assert_eq!(p.scroll_factor, Vec2::new(0.5, 0.7));
    }
}
