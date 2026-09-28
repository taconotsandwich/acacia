use crate::registry::NodeComponentDescriptor;
use crate::{NodeComponentRegistry, NodeError};
use acacia_api_desc as desc;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use acacia_binary::Table;
use acacia_binary::Value;
use acacia_core::ComponentTypeId;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use acacia_ecs::TagRegistry;
use acacia_ecs::Tags;
use alloc::{string::ToString, sync::Arc, vec::Vec};

pub fn register_tags_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("Tags").is_some() {
        return;
    }
    let decode = Arc::new(|world: &mut acacia_ecs::World, entity, value: &Value| {
        let invalid = |message| NodeError::ComponentDeserialize {
            component: "Tags".to_string(),
            message,
        };
        let table = value
            .as_table()
            .ok_or_else(|| invalid("expected a table".to_string()))?;
        let names = match table.get("names") {
            None => Vec::new(),
            Some(value) => value
                .as_array()
                .ok_or_else(|| invalid("names must be an array".to_string()))?
                .iter()
                .map(|value| {
                    value
                        .as_str()
                        .ok_or_else(|| invalid("tag names must be strings".to_string()))
                })
                .collect::<Result<Vec<_>, _>>()?,
        };
        if names.is_empty() {
            Tags::register(world);
            world.add_component(entity, Tags::default());
            Ok(())
        } else {
            world.set_tags(entity, names).map_err(invalid)
        }
    });
    let mut component = desc::component_descriptor!(
        desc::DescriptorKey::new("acacia.core.Tags").unwrap(),
        "Tags",
        "Tags",
        desc::ComponentCategory::Core,
        desc::ComponentClassification::authoring(),
        desc::ComponentDimension::Any,
    );
    component.fields.push(desc::field_descriptor!(
        "names",
        "Tags",
        desc::FieldType::Array {
            element: alloc::boxed::Box::new(desc::FieldType::String)
        }
    ));
    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        "Tags",
        component,
        ComponentTypeId::of::<Tags>(),
        decode,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    let descriptor = descriptor.with_authoring(
        Arc::new(|world, entity| {
            let Some(tags) = world.get_component::<Tags>(entity) else {
                return Ok(None);
            };
            let registry = world.get_resource::<TagRegistry>();
            let names = tags
                .iter()
                .map(|tag| {
                    registry
                        .as_ref()
                        .and_then(|registry| registry.name(tag))
                        .map(|name| Value::String(name.to_string()))
                        .ok_or_else(|| NodeError::ComponentDeserialize {
                            component: "Tags".to_string(),
                            message: "tag ID is not registered".to_string(),
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut table = Table::new();
            table.insert("names".to_string(), Value::Array(names));
            Ok(Some(Value::Table(table)))
        }),
        Some(Arc::new(|| {
            let mut table = Table::new();
            table.insert("names".to_string(), Value::Array(Vec::new()));
            Ok(Value::Table(table))
        })),
    );
    registry.register_custom(descriptor);
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use super::*;
    #[test]
    fn tags_persist_names_and_resolve_against_the_destination_registry() {
        let mut descriptors = NodeComponentRegistry::new();
        register_tags_descriptor(&mut descriptors);
        let descriptor = descriptors.get_by_name("Tags").unwrap();
        let mut source = acacia_ecs::World::new();
        source.insert_resource(TagRegistry::new(["Enemy.Boss", "Quest.Target"]).unwrap());
        let original = source.spawn();
        source
            .set_tags(original, ["Enemy.Boss", "Quest.Target"])
            .unwrap();
        let value = descriptor.serialize_fn.as_ref().unwrap()(&source, original)
            .unwrap()
            .unwrap();
        let mut target = acacia_ecs::World::new();
        target.insert_resource(TagRegistry::new(["Added", "Enemy.Boss", "Quest.Target"]).unwrap());
        let loaded = target.spawn();
        (descriptor.deserialize_fn)(&mut target, loaded, &value).unwrap();
        assert_eq!(
            descriptor.serialize_fn.as_ref().unwrap()(&target, loaded).unwrap(),
            Some(value)
        );
        let before = target.get_component::<Tags>(loaded).unwrap().clone();
        let mut invalid = Table::new();
        invalid.insert(
            "names".to_string(),
            Value::Array(alloc::vec![Value::String("Unknown".to_string())]),
        );
        assert!((descriptor.deserialize_fn)(&mut target, loaded, &Value::Table(invalid)).is_err());
        assert_eq!(*target.get_component::<Tags>(loaded).unwrap(), before);
    }
}
