use alloc::string::ToString;
use alloc::sync::Arc;
use alloc::vec::Vec;

use acacia_api_desc as desc;
use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;
use acacia_ecs::disable::Disabled;
use acacia_ecs::layers::RenderLayers;

use crate::error::NodeError;
use crate::registry::{NodeComponentDescriptor, NodeComponentRegistry};

pub fn register_render_layers_node_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("RenderLayers").is_some() {
        return;
    }

    let deserialize_fn: crate::registry::DeserializeFn = Arc::new(|world, entity, value| {
        let table = value.as_table().ok_or_else(|| NodeError::ComponentDeserialize {
            component: "RenderLayers".to_string(),
            message: "expected value table".to_string(),
        })?;
        let layers = match table.get("mask") {
            Some(mask) => {
                let mask = mask.as_integer().ok_or_else(|| NodeError::ComponentDeserialize {
                    component: "RenderLayers".to_string(),
                    message: "field 'mask' must be an integer".to_string(),
                })?;
                RenderLayers(u32::try_from(mask).map_err(|_| NodeError::ComponentDeserialize {
                    component: "RenderLayers".to_string(),
                    message: "field 'mask' must fit in u32".to_string(),
                })?)
            }
            None => RenderLayers::default(),
        };
        world.add_component(entity, layers);
        Ok(())
    });

    let mut component_descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.core.RenderLayers").unwrap(),
        "RenderLayers",
        "RenderLayers",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    )
    .with_icon(desc::EditorIcons::SQUARE_2_STACK);
    let mask_field = desc::field_descriptor!("mask", "Mask", desc::FieldType::U32);
    #[cfg(feature = "authoring")]
    let mask_field = {
        let mut mask_field = mask_field;
        mask_field.attributes.push(desc::FieldAttribute::marker("RenderLayers"));
        mask_field
    };
    component_descriptor.fields.push(mask_field);
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "RenderLayers",
        component_descriptor,
        ComponentTypeId::of::<RenderLayers>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    let descriptor = {
        let serialize_fn: crate::registry::SerializeFn = Arc::new(|world, entity| {
            let Some(layers) = world.get_component::<RenderLayers>(entity) else {
                return Ok(None);
            };
            Ok(Some(render_layers_value(*layers)))
        });
        let default_fn: crate::registry::DefaultFn = Arc::new(|| Ok(render_layers_value(RenderLayers::default())));
        descriptor.with_authoring(serialize_fn, Some(default_fn))
    };
    registry.register_custom(descriptor);
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn render_layers_value(layers: RenderLayers) -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert("mask".to_string(), acacia_binary::Value::Integer(layers.0 as i64));
    acacia_binary::Value::Table(table)
}

pub(crate) fn register_disabled_node_descriptor(registry: &mut NodeComponentRegistry) {
    let deserialize_fn = Arc::new(|world: &mut World, entity: Entity, value: &acacia_binary::Value| {
        if !value.is_table() {
            return Err(NodeError::ComponentDeserialize {
                component: "acacia.core.Disabled".to_string(),
                message: "Disabled marker must be an empty table".to_string(),
            });
        }
        world.add_component(entity, Disabled);
        Ok(())
    });
    let key = acacia_api_desc::DescriptorKey::new("acacia.core.Disabled".to_string())
        .expect("disabled descriptor key is valid");
    let component_descriptor = desc::component_descriptor!(
        key,
        "Disabled",
        "Disabled",
        desc::ComponentCategory::Custom("node".to_string()),
        desc::ComponentClassification::hidden_serializable(),
        desc::ComponentDimension::Any,
    )
    .with_icon(desc::EditorIcons::NO_SYMBOL);
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "acacia.core.Disabled",
        component_descriptor,
        ComponentTypeId::of::<Disabled>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    let descriptor = {
        let serialize_fn = Arc::new(|world: &World, entity: Entity| {
            Ok(world
                .get_component::<Disabled>(entity)
                .map(|_| acacia_binary::Value::Table(acacia_binary::Table::new())))
        });
        descriptor.with_authoring(serialize_fn, None)
    };
    registry.register_custom(descriptor);
}
