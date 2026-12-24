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
        parse_entity_ref_id(component, field, table.get(field))?;
        Ok(None)
    }
}

/// The node id one authored reference names. An absent, blank or nil id is
/// unassigned; `field` is the path decode errors quote.
fn parse_entity_ref_id(component: &str, field: &str, value: Option<&Value>) -> Result<Option<uuid::Uuid>, NodeError> {
    let Some(value) = value else {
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
        let target = match parse_entity_ref_id(component, field, table.get(field))? {
            Some(id) => Some(
                world
                    .lookup_by_id(id)
                    .ok_or_else(|| field_error(component, field, "does not resolve to a node"))?,
            ),
            None => None,
        };
        deserialize(world, entity, value)?;
        if let Some(target) = target
            && let Some(mut component_mut) = world.get_component_mut::<C>(entity)
        {
            set(&mut component_mut, Some(target));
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

/// The node ids an authored list of node references names, in authored order.
///
/// Each element follows the single reference's rules: a blank or nil id is
/// unassigned and drops out, anything else must be a UUID string.
fn parse_entity_ref_list_ids(component: &str, field: &str, table: &Table) -> Result<Vec<uuid::Uuid>, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(Vec::new());
    };
    let Some(elements) = value.as_array() else {
        return Err(field_error(component, field, "must be an array of node id strings"));
    };
    let mut ids = Vec::with_capacity(elements.len());
    for element in elements {
        let Some(raw) = element.as_str() else {
            return Err(field_error(component, field, "must be an array of node id strings"));
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let id = uuid::Uuid::parse_str(trimmed)
            .map_err(|error| field_error(component, field, format!("has invalid UUID: {error}")))?;
        if !id.is_nil() {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Wraps a [`NodeComponentDescriptor`] so `field` resolves and serializes its
/// list of `Entity` references against `World`'s persistent UUID table, the
/// list form of [`with_optional_entity_ref`].
///
/// The field holds an array of node id strings. Load resolves every id and
/// fails the component, as the single reference does, when one names no node;
/// a repeated id stays repeated. Save writes each listed entity's id in list
/// order and leaves out an entity that has none, and the default value holds
/// an empty list.
pub fn with_entity_ref_list<C: Component>(
    mut registration: NodeComponentDescriptor,
    field: &'static str,
    get: fn(&C) -> &[Entity],
    set: fn(&mut C, Vec<Entity>),
) -> NodeComponentDescriptor {
    #[cfg(not(any(feature = "authoring", all(test, feature = "std"))))]
    let _ = get;

    let deserialize = registration.deserialize_fn;
    let component = registration.name;
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        let table = expect_table(value, component)?;
        let targets = parse_entity_ref_list_ids(component, field, table)?
            .into_iter()
            .map(|id| {
                world
                    .lookup_by_id(id)
                    .ok_or_else(|| field_error(component, field, "does not resolve to a node"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        deserialize(world, entity, value)?;
        if !targets.is_empty()
            && let Some(mut component_mut) = world.get_component_mut::<C>(entity)
        {
            set(&mut component_mut, targets);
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
                    .iter()
                    .filter_map(|target| world.get_entity_id(*target))
                    .map(|id| Value::String(id.hyphenated().to_string()))
                    .collect();
                table.insert(field.to_string(), Value::Array(encoded));
            }
            Ok(Some(value))
        }));
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    if let Some(default) = registration.default_fn {
        registration.default_fn = Some(Arc::new(move || {
            let mut value = default()?;
            if let Some(table) = value.as_table_mut() {
                table.insert(field.to_string(), Value::Array(Vec::new()));
            }
            Ok(value)
        }));
    }

    registration
}

/// The node id each row of an authored list of tables names under `key`, in
/// row order, `None` for a row whose id is absent, blank or nil.
fn parse_entity_ref_row_ids(
    component: &str,
    field: &str,
    key: &str,
    table: &Table,
) -> Result<Vec<Option<uuid::Uuid>>, NodeError> {
    let Some(value) = table.get(field) else {
        return Ok(Vec::new());
    };
    let Some(rows) = value.as_array() else {
        return Err(field_error(component, field, "must be an array of tables"));
    };
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let row_path = format!("{field}[{index}]");
            let row = row
                .as_table()
                .ok_or_else(|| field_error(component, &row_path, "must be a table"))?;
            parse_entity_ref_id(component, &format!("{row_path}.{key}"), row.get(key))
        })
        .collect()
}

/// Wraps a [`NodeComponentDescriptor`] so the `key` of every row of the list
/// of tables `field` resolves and serializes as one `Entity` reference, the
/// row form of [`with_optional_entity_ref`].
///
/// The component's own codec owns the rows and writes `key` as a blank id.
/// Load resolves each row's id and fails the component when one names no
/// node; a row with no id keeps whatever its decoder gave it. Save writes the
/// id of the entity `get` reports for each row, blank when there is none.
pub fn with_entity_ref_rows<C: Component>(
    mut registration: NodeComponentDescriptor,
    field: &'static str,
    key: &'static str,
    get: fn(&C, usize) -> Option<Entity>,
    set: fn(&mut C, usize, Entity),
) -> NodeComponentDescriptor {
    #[cfg(not(any(feature = "authoring", all(test, feature = "std"))))]
    let _ = get;

    let deserialize = registration.deserialize_fn;
    let component = registration.name;
    registration.deserialize_fn = Arc::new(move |world, entity, value| {
        let table = expect_table(value, component)?;
        let targets = parse_entity_ref_row_ids(component, field, key, table)?
            .into_iter()
            .enumerate()
            .map(|(index, id)| match id {
                Some(id) => world.lookup_by_id(id).map(Some).ok_or_else(|| {
                    field_error(
                        component,
                        &format!("{field}[{index}].{key}"),
                        "does not resolve to a node",
                    )
                }),
                None => Ok(None),
            })
            .collect::<Result<Vec<_>, _>>()?;
        deserialize(world, entity, value)?;
        if let Some(mut component_mut) = world.get_component_mut::<C>(entity) {
            for (index, target) in targets.into_iter().enumerate() {
                if let Some(target) = target {
                    set(&mut component_mut, index, target);
                }
            }
        }
        Ok(())
    });

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    if let Some(serialize) = registration.serialize_fn {
        registration.serialize_fn = Some(Arc::new(move |world, entity| {
            let Some(mut value) = serialize(world, entity)? else {
                return Ok(None);
            };
            let rows = value
                .as_table_mut()
                .and_then(|table| table.get_mut(field))
                .and_then(Value::as_array_mut);
            if let (Some(component_ref), Some(rows)) = (world.get_component::<C>(entity), rows) {
                for (index, row) in rows.iter_mut().enumerate() {
                    if let Some(row) = row.as_table_mut() {
                        let encoded = get(&component_ref, index)
                            .and_then(|target| world.get_entity_id(target))
                            .map(|id| id.hyphenated().to_string())
                            .unwrap_or_default();
                        row.insert(key.to_string(), Value::String(encoded));
                    }
                }
            }
            Ok(Some(value))
        }));
    }

    registration
}

#[cfg(all(test, feature = "std"))]
#[path = "../tests/node_component/entity_ref.rs"]
mod tests;
