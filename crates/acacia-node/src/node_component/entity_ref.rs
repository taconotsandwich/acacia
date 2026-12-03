use alloc::format;
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use acacia_api_desc::{FieldDescriptor, FieldType};
use acacia_binary::{Table, Value};
use acacia_core::Entity;
use acacia_ecs::Component;

use super::{DescriptorFieldGroup, expect_table, field_error};
use crate::error::NodeError;
use crate::registry::NodeComponentDescriptor;

/// Authored node-reference adapter for an optional `Entity` handle on a
/// component.
///
/// The field serializes as an empty string when unassigned or when no
/// structural `&World` ID map is supplied (pure [`NodeComponent::encode_component`]);
/// [`with_optional_entity_ref`] resolves and formats UUIDs against the live
/// `World` during node load and save.
pub struct OptionalEntityRefField;

impl DescriptorFieldGroup for OptionalEntityRefField {
    type Value = Option<Entity>;

    fn group_fields(field: &str, _display: &str) -> Vec<FieldDescriptor> {
        vec![acacia_api_desc::field_descriptor!(
            field.to_string(),
            _display.to_string(),
            FieldType::EntityRef,
        )]
    }

    fn encode_group(_value: &Self::Value, field: &str, table: &mut Table) {
        table.insert(field.to_string(), Value::String(String::new()));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        parse_entity_ref_id(component, field, table)?;
        Ok(None)
    }
}

fn parse_entity_ref_id(component: &str, field: &str, table: &Table) -> Result<Option<uuid::Uuid>, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(None);
    };
    let Some(raw) = value.as_str() else {
        return Err(field_error(component, field, "must be a node id string"));
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let id = uuid::Uuid::parse_str(trimmed)
        .map_err(|error| field_error(component, field, format!("has invalid UUID: {error}")))?;
    Ok((!id.is_nil()).then_some(id))
}

/// Wraps a [`NodeComponentDescriptor`] so `field` resolves and serializes its
/// `Option<Entity>` reference against `World`'s persistent UUID table.
pub fn with_optional_entity_ref<C: Component>(
    mut registration: NodeComponentDescriptor,
    field: &'static str,
    get: fn(&C) -> Option<Entity>,
    set: fn(&mut C, Option<Entity>),
) -> NodeComponentDescriptor {
    #[cfg(not(any(feature = "authoring", all(test, feature = "std"))))]
    let _ = get;

    let deserialize = registration.deserialize_fn;
    let component = registration.name;
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        let table = expect_table(value, component)?;
        let target = match parse_entity_ref_id(component, field, table)? {
            Some(id) => Some(
                world
                    .lookup_by_id(id)
                    .ok_or_else(|| field_error(component, field, "does not resolve to a node"))?,
            ),
            None => None,
        };
        deserialize(world, entity, value)?;
        if let Some(target) = target
            && let Some(component_mut) = world.get_component_mut::<C>(entity)
        {
            set(component_mut, Some(target));
        }
        Ok(())
    });

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    if let Some(serialize) = registration.serialize_fn {
        registration.serialize_fn = Some(Arc::new(move |world, entity| {
            let Some(mut value) = serialize(world, entity)? else {
                return Ok(None);
            };
            if let (Some(component_ref), Some(table)) = (world.get_component::<C>(entity), value.as_table_mut()) {
                let encoded = get(&component_ref)
                    .and_then(|target| world.get_entity_id(target))
                    .map(|id| id.hyphenated().to_string())
                    .unwrap_or_default();
                table.insert(field.to_string(), Value::String(encoded));
            }
            Ok(Some(value))
        }));
    }

    registration
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/node_component/entity_ref.rs"]
mod tests;
