use acacia_node::file::COMPONENT_FIELDS_FIELD;
use acacia_node::node_instance::{OverrideDelta, OVERRIDE_SCHEMA};
use acacia_node::TransformData2D;

use super::EditorStateError;

pub(super) fn v1_override_delta(
    existing: Option<&acacia_binary::Table>,
    node_id: &str,
) -> Result<acacia_binary::Table, EditorStateError> {
    if let Some(existing) = existing {
        OverrideDelta::new(Some(existing)).map_err(|source| {
            EditorStateError::InvalidNodeInstanceOverrides {
                node_id: node_id.to_string(),
                source,
            }
        })?;
        Ok(existing.clone())
    } else {
        let mut overrides = acacia_binary::Table::new();
        overrides.insert(
            "schema".to_string(),
            acacia_binary::Value::Integer(OVERRIDE_SCHEMA),
        );
        Ok(overrides)
    }
}

fn ensure_table<'a>(
    parent: &'a mut acacia_binary::Table,
    key: &str,
) -> &'a mut acacia_binary::Table {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
    if !entry.is_table() {
        *entry = acacia_binary::Value::Table(acacia_binary::Table::new());
    }
    entry.as_table_mut().expect("entry coerced to table")
}

/// Navigate to (creating) the `components` table for `node_key` inside an
/// instance `overrides` delta (`"self"` => root level, else `nodes.<uuid>`).
fn override_section_table<'a>(
    overrides: &'a mut acacia_binary::Table,
    node_key: &str,
    section: &str,
) -> &'a mut acacia_binary::Table {
    if node_key == "self" {
        ensure_table(overrides, section)
    } else {
        let nodes = ensure_table(overrides, "nodes");
        let node = ensure_table(nodes, node_key);
        ensure_table(node, section)
    }
}

fn override_node_table<'a>(
    overrides: &'a mut acacia_binary::Table,
    node_key: &str,
) -> &'a mut acacia_binary::Table {
    if node_key == "self" {
        overrides
    } else {
        let nodes = ensure_table(overrides, "nodes");
        ensure_table(nodes, node_key)
    }
}

pub(super) fn set_override_field(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    component: &str,
    field: &str,
    value: acacia_binary::Value,
) {
    set_override_owner_field(overrides, node_key, "components", component, field, value);
}

pub(super) fn set_override_field_canonical(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    storage_key: &str,
    field_id: &str,
    value: acacia_binary::Value,
) {
    let components = override_section_table(overrides, node_key, "components");
    let component_table = ensure_table(components, storage_key);
    let fields = ensure_table(component_table, COMPONENT_FIELDS_FIELD);
    fields.insert(field_id.to_string(), value);
}

pub(super) fn set_override_owner_field(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    section: &str,
    owner: &str,
    field: &str,
    value: acacia_binary::Value,
) {
    let owners = override_section_table(overrides, node_key, section);
    let component_table = ensure_table(owners, owner);
    component_table.insert(field.to_string(), value);
}

pub(super) fn set_override_owner_table(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    section: &str,
    owner: &str,
    value: acacia_binary::Table,
) {
    override_section_table(overrides, node_key, section)
        .insert(owner.to_string(), acacia_binary::Value::Table(value));
}

pub(super) fn remove_override_owner(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    section: &str,
    owner: &str,
) {
    let owners = if node_key == "self" {
        overrides
            .get_mut(section)
            .and_then(acacia_binary::Value::as_table_mut)
    } else {
        overrides
            .get_mut("nodes")
            .and_then(acacia_binary::Value::as_table_mut)
            .and_then(|nodes| nodes.get_mut(node_key))
            .and_then(acacia_binary::Value::as_table_mut)
            .and_then(|node| node.get_mut(section))
            .and_then(acacia_binary::Value::as_table_mut)
    };
    if let Some(owners) = owners {
        owners.remove(owner);
    }
}

pub(super) fn set_override_owner_removed(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    structural_field: &str,
    owner: &str,
    removed: bool,
) {
    let structural = overrides
        .entry("structural".to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()))
        .as_table_mut()
        .expect("structural override is always a table");
    let removals = structural
        .entry(structural_field.to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()))
        .as_table_mut()
        .expect("structural owner removals are always a table");
    let mut values = removals
        .get(node_key)
        .and_then(acacia_binary::Value::as_array)
        .cloned()
        .unwrap_or_default();
    values.retain(|value| value.as_str() != Some(owner));
    if removed {
        values.push(acacia_binary::Value::String(owner.to_string()));
        values.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
    }
    if values.is_empty() {
        removals.remove(node_key);
    } else {
        removals.insert(node_key.to_string(), acacia_binary::Value::Array(values));
    }
}

pub(super) fn set_override_refs(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    refs: acacia_binary::Value,
) {
    override_node_table(overrides, node_key).insert("refs".to_string(), refs);
}

pub(super) fn set_override_transform(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    transform_key: &str,
    value: acacia_binary::Table,
) {
    let nodes = ensure_table(overrides, "nodes");
    let node = ensure_table(nodes, node_key);
    node.insert(
        transform_key.to_string(),
        acacia_binary::Value::Table(value),
    );
}

pub(super) fn remove_override_transform(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    transform_key: &str,
) {
    let Some(node) = overrides
        .get_mut("nodes")
        .and_then(acacia_binary::Value::as_table_mut)
        .and_then(|nodes| nodes.get_mut(node_key))
        .and_then(acacia_binary::Value::as_table_mut)
    else {
        return;
    };
    node.remove(transform_key);
}

fn toml_f32_array_value<const N: usize>(values: [f32; N]) -> acacia_binary::Value {
    acacia_binary::Value::Array(
        values
            .into_iter()
            .map(|value| acacia_binary::Value::Float(value as f64))
            .collect(),
    )
}

pub(super) fn transform_3d_override_table(
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
) -> acacia_binary::Table {
    let mut table = acacia_binary::Table::new();
    table.insert("position".to_string(), toml_f32_array_value(position));
    table.insert("rotation".to_string(), toml_f32_array_value(rotation));
    table.insert("scale".to_string(), toml_f32_array_value(scale));
    table
}

pub(super) fn transform_2d_override_table(transform: &TransformData2D) -> acacia_binary::Table {
    let mut table = acacia_binary::Table::new();
    table.insert(
        "position".to_string(),
        toml_f32_array_value(transform.position),
    );
    table.insert(
        "rotation".to_string(),
        acacia_binary::Value::Float(transform.rotation as f64),
    );
    table.insert("scale".to_string(), toml_f32_array_value(transform.scale));
    let metadata = acacia_binary::Table::from_iter([(
        "enabled".to_string(),
        acacia_binary::Value::Boolean(transform.metadata.enabled),
    )]);
    table.insert(
        acacia_node::COMPONENT_METADATA_TABLE.into(),
        acacia_binary::Value::Table(metadata),
    );
    table
}

fn existing_override_components_table<'a>(
    overrides: &'a mut acacia_binary::Table,
    node_key: &str,
) -> Option<&'a mut acacia_binary::Table> {
    if node_key == "self" {
        overrides
            .get_mut("components")
            .and_then(acacia_binary::Value::as_table_mut)
    } else {
        overrides
            .get_mut("nodes")
            .and_then(acacia_binary::Value::as_table_mut)
            .and_then(|nodes| nodes.get_mut(node_key))
            .and_then(acacia_binary::Value::as_table_mut)
            .and_then(|node| node.get_mut("components"))
            .and_then(acacia_binary::Value::as_table_mut)
    }
}

pub(super) fn remove_override_field(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    component: &str,
    field: &str,
) {
    remove_override_owner_field(overrides, node_key, "components", component, field);
}

pub(super) fn remove_override_field_canonical(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    storage_key: &str,
    field_id: &str,
) {
    if let Some(components) = existing_override_components_table(overrides, node_key) {
        if let Some(component_table) = components
            .get_mut(storage_key)
            .and_then(acacia_binary::Value::as_table_mut)
        {
            if let Some(fields) = component_table
                .get_mut(COMPONENT_FIELDS_FIELD)
                .and_then(acacia_binary::Value::as_table_mut)
            {
                fields.remove(field_id);
                if fields.is_empty() {
                    component_table.remove(COMPONENT_FIELDS_FIELD);
                }
            }
            if component_table.is_empty() {
                components.remove(storage_key);
            }
        }
    }
}

pub(super) fn remove_override_owner_field(
    overrides: &mut acacia_binary::Table,
    node_key: &str,
    section: &str,
    owner: &str,
    field: &str,
) {
    let owners = if node_key == "self" {
        overrides
            .get_mut(section)
            .and_then(acacia_binary::Value::as_table_mut)
    } else {
        overrides
            .get_mut("nodes")
            .and_then(acacia_binary::Value::as_table_mut)
            .and_then(|nodes| nodes.get_mut(node_key))
            .and_then(acacia_binary::Value::as_table_mut)
            .and_then(|node| node.get_mut(section))
            .and_then(acacia_binary::Value::as_table_mut)
    };
    if let Some(owners) = owners {
        if let Some(owner_table) = owners
            .get_mut(owner)
            .and_then(acacia_binary::Value::as_table_mut)
        {
            owner_table.remove(field);
            if owner_table.is_empty() {
                owners.remove(owner);
            }
        }
    }
}

pub(super) fn remove_override_refs(overrides: &mut acacia_binary::Table, node_key: &str) {
    if node_key == "self" {
        overrides.remove("refs");
        return;
    }
    if let Some(node) = overrides
        .get_mut("nodes")
        .and_then(acacia_binary::Value::as_table_mut)
        .and_then(|nodes| nodes.get_mut(node_key))
        .and_then(acacia_binary::Value::as_table_mut)
    {
        node.remove("refs");
    }
}

/// Drop empty `components` / `nodes.<uuid>` / `nodes` containers so the saved
/// delta stays minimal.
pub(super) fn prune_overrides(overrides: &mut acacia_binary::Table) {
    if overrides
        .get("components")
        .and_then(acacia_binary::Value::as_table)
        .is_some_and(acacia_binary::Table::is_empty)
    {
        overrides.remove("components");
    }
    if overrides
        .get("scripts")
        .and_then(acacia_binary::Value::as_table)
        .is_some_and(acacia_binary::Table::is_empty)
    {
        overrides.remove("scripts");
    }
    if let Some(nodes) = overrides
        .get_mut("nodes")
        .and_then(acacia_binary::Value::as_table_mut)
    {
        nodes.retain(|_, value| {
            let Some(node) = value.as_table_mut() else {
                return true;
            };
            if node
                .get("components")
                .and_then(acacia_binary::Value::as_table)
                .is_some_and(acacia_binary::Table::is_empty)
            {
                node.remove("components");
            }
            if node
                .get("scripts")
                .and_then(acacia_binary::Value::as_table)
                .is_some_and(acacia_binary::Table::is_empty)
            {
                node.remove("scripts");
            }
            !node.is_empty()
        });
        if nodes.is_empty() {
            overrides.remove("nodes");
        }
    }
    if let Some(structural) = overrides
        .get_mut("structural")
        .and_then(acacia_binary::Value::as_table_mut)
    {
        for field in ["removed_components", "removed_scripts"] {
            if let Some(removals) = structural
                .get_mut(field)
                .and_then(acacia_binary::Value::as_table_mut)
            {
                removals
                    .retain(|_, value| value.as_array().is_some_and(|values| !values.is_empty()));
                if removals.is_empty() {
                    structural.remove(field);
                }
            }
        }
        if structural.is_empty() {
            overrides.remove("structural");
        }
    }
    if overrides.len() == 1
        && overrides
            .get("schema")
            .and_then(acacia_binary::Value::as_integer)
            == Some(OVERRIDE_SCHEMA)
    {
        overrides.remove("schema");
    }
}

#[path = "node_instance_overrides/apply.rs"]
mod apply;
pub(super) use apply::apply_node_asset_overrides_to_node_file;
