use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::disable::Disabled;
use acacia_ecs::tags::Layers;
use acacia_ecs::World;

use crate::error::NodeError;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

pub fn register_layers_node_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Layers").is_some() {
        return;
    }

    let serialize_fn: crate::registry::SerializeFn = Arc::new(|world, entity| {
        let layers = world.get_component::<Layers>(entity)?;
        let mut table = acacia_binary::Table::new();
        table.insert(
            "mask".to_string(),
            acacia_binary::Value::Integer(layers.0 as i64),
        );
        Some(acacia_binary::Value::Table(table))
    });

    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "Layers".to_string(),
                message: "expected value table".to_string(),
            })?;
        let mask = table
            .get("mask")
            .and_then(acacia_binary::Value::as_integer)
            .ok_or_else(|| NodeError::ComponentDeserialize {
                component: "Layers".to_string(),
                message: "field 'mask' must be an integer".to_string(),
            })?;
        if !(0..=u32::MAX as i64).contains(&mask) {
            return Err(NodeError::ComponentDeserialize {
                component: "Layers".to_string(),
                message: "field 'mask' must fit in u32".to_string(),
            });
        }
        world.add_component(entity, Layers(mask as u32));
        Ok(())
    });

    let mut component_descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.core.Layers").unwrap(),
        "Layers",
        "Layers",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        // A layer mask is dimension-agnostic data; it works on any node.
        desc::ComponentDimension::Any,
    );
    let mut mask_field = desc::FieldDescriptor::new("mask", "Mask", desc::FieldType::U32);
    // The membership mask is a 32-bit layer bitmask: the `Flags` attribute drives
    // the inspector's layer-mask checklist (decoding authored layer names) rather
    // than a raw integer field. The same attribute name backs the C# `[Flags]`
    // script-field mapping, so both share one widget.
    mask_field
        .attributes
        .push(desc::FieldAttribute::marker("Flags"));
    component_descriptor.fields.push(mask_field);

    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        "Layers",
        component_descriptor,
        ComponentTypeId::of::<Layers>(),
        serialize_fn,
        deserialize_fn,
        None,
        Vec::new(),
    ));
}

pub(crate) fn register_disabled_node_descriptor(registry: &mut NodeComponentRegistry) {
    let serialize_fn = Arc::new(|world: &World, entity: Entity| {
        world
            .get_component::<Disabled>(entity)
            .map(|_| acacia_binary::Value::Table(acacia_binary::Table::new()))
    });
    let deserialize_fn = Arc::new(
        |world: &mut World, entity: Entity, value: &acacia_binary::Value| {
            if !value.is_table() {
                return Err(NodeError::ComponentDeserialize {
                    component: "acacia.core.Disabled".to_string(),
                    message: "Disabled marker must be an empty table".to_string(),
                });
            }
            world.add_component(entity, Disabled);
            Ok(())
        },
    );
    let component_descriptor = desc::ComponentDescriptor::new(
        desc::DescriptorKey::new("acacia.core.Disabled".to_string())
            .expect("disabled descriptor key is valid"),
        "Disabled",
        "Disabled",
        desc::ComponentCategory::Custom("node".to_string()),
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    );
    registry.register_custom(NodeComponentDescriptor::with_component_descriptor(
        "acacia.core.Disabled",
        component_descriptor,
        ComponentTypeId::of::<Disabled>(),
        serialize_fn,
        deserialize_fn,
        None,
        Vec::new(),
    ));
}
