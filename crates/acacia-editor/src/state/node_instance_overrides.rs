use std::collections::HashSet;

use acacia_node::file::COMPONENT_FIELDS_FIELD;
use acacia_node::node_instance::{OverrideDelta, OVERRIDE_SCHEMA};
use acacia_node::{NodeFile, Transform2DData, Transform3DData};
use uuid::Uuid;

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

pub(super) fn transform_2d_override_table(transform: &Transform2DData) -> acacia_binary::Table {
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

pub(super) fn apply_node_asset_overrides_to_node_file(
    node_asset: &mut NodeFile,
    overrides: &acacia_binary::Table,
) -> Result<(), String> {
    OverrideDelta::new(Some(overrides)).map_err(|error| error.to_string())?;
    if overrides.is_empty() {
        return Ok(());
    }
    let roots = node_asset
        .nodes
        .iter()
        .filter(|node| node.parent.is_none())
        .map(|node| node.id)
        .collect::<Vec<_>>();
    let [root_id] = roots.as_slice() else {
        return Err(format!(
            "expected exactly one node asset root, found {}",
            roots.len()
        ));
    };

    if let Some(components) = overrides
        .get("components")
        .and_then(acacia_binary::Value::as_table)
    {
        if let Some(root) = node_asset.nodes.iter_mut().find(|node| node.id == *root_id) {
            merge_value_table(&mut root.components, components);
        }
    }
    if let Some(scripts) = overrides
        .get("scripts")
        .and_then(acacia_binary::Value::as_table)
    {
        if let Some(root) = node_asset.nodes.iter_mut().find(|node| node.id == *root_id) {
            merge_value_table(&mut root.scripts, scripts);
        }
    }
    if let Some(refs) = overrides.get("refs") {
        if let Some(root) = node_asset.nodes.iter_mut().find(|node| node.id == *root_id) {
            root.refs = acacia_binary::from_value(refs.clone()).map_err(|error| {
                format!("invalid serialized-reference override for node {root_id}: {error}")
            })?;
        }
    }

    if let Some(nodes) = overrides
        .get("nodes")
        .and_then(acacia_binary::Value::as_table)
    {
        for (node_key, delta) in nodes {
            let Ok(node_id) = node_key.parse::<Uuid>() else {
                continue;
            };
            let Some(node) = node_asset.nodes.iter_mut().find(|node| node.id == node_id) else {
                continue;
            };
            let Some(delta) = delta.as_table() else {
                continue;
            };
            if let Some(components) = delta
                .get("components")
                .and_then(acacia_binary::Value::as_table)
            {
                merge_value_table(&mut node.components, components);
            }
            if let Some(scripts) = delta
                .get("scripts")
                .and_then(acacia_binary::Value::as_table)
            {
                merge_value_table(&mut node.scripts, scripts);
            }
            if let Some(refs) = delta.get("refs") {
                node.refs = acacia_binary::from_value(refs.clone()).map_err(|error| {
                    format!("invalid serialized-reference override for node {node_id}: {error}")
                })?;
            }
            if let Some(transform) = delta
                .get("transform_3d")
                .and_then(acacia_binary::Value::as_table)
            {
                apply_transform_3d_table(&mut node.transform_3d, transform)?;
            }
            if let Some(transform) = delta
                .get("transform_2d")
                .and_then(acacia_binary::Value::as_table)
            {
                apply_transform_2d_table(&mut node.transform_2d, transform)?;
            }
        }
    }

    if let Some(structural) = overrides
        .get("structural")
        .and_then(acacia_binary::Value::as_table)
    {
        apply_removed_components(node_asset, *root_id, structural);
        apply_removed_scripts(node_asset, *root_id, structural);
        apply_removed_nodes(node_asset, structural);
    }

    Ok(())
}

fn apply_removed_scripts(
    node_asset: &mut NodeFile,
    root_id: Uuid,
    structural: &acacia_binary::Table,
) {
    let Some(removed) = structural
        .get("removed_scripts")
        .and_then(acacia_binary::Value::as_table)
    else {
        return;
    };
    for (node_key, scripts) in removed {
        let node_id = if node_key == "self" {
            Some(root_id)
        } else {
            node_key.parse::<Uuid>().ok()
        };
        let Some(node_id) = node_id else {
            continue;
        };
        let Some(node) = node_asset.nodes.iter_mut().find(|node| node.id == node_id) else {
            continue;
        };
        let Some(scripts) = scripts.as_array() else {
            continue;
        };
        for script in scripts.iter().filter_map(acacia_binary::Value::as_str) {
            node.scripts.remove(script);
        }
    }
}

fn merge_value_table(target: &mut acacia_binary::Table, delta: &acacia_binary::Table) {
    for (key, value) in delta {
        match (target.get_mut(key), value) {
            (
                Some(acacia_binary::Value::Table(target_table)),
                acacia_binary::Value::Table(delta_table),
            ) => {
                merge_value_table(target_table, delta_table);
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn apply_removed_components(
    node_asset: &mut NodeFile,
    root_id: Uuid,
    structural: &acacia_binary::Table,
) {
    let Some(removed) = structural
        .get("removed_components")
        .and_then(acacia_binary::Value::as_table)
    else {
        return;
    };
    for (node_key, components) in removed {
        let node_id = if node_key == "self" {
            Some(root_id)
        } else {
            node_key.parse::<Uuid>().ok()
        };
        let Some(node_id) = node_id else {
            continue;
        };
        let Some(node) = node_asset.nodes.iter_mut().find(|node| node.id == node_id) else {
            continue;
        };
        let Some(components) = components.as_array() else {
            continue;
        };
        for component in components.iter().filter_map(acacia_binary::Value::as_str) {
            node.components.remove(component);
        }
    }
}

fn apply_removed_nodes(node_asset: &mut NodeFile, structural: &acacia_binary::Table) {
    let Some(removed) = structural
        .get("removed_nodes")
        .and_then(acacia_binary::Value::as_array)
    else {
        return;
    };
    let mut removed = removed
        .iter()
        .filter_map(acacia_binary::Value::as_str)
        .filter_map(|value| value.parse::<Uuid>().ok())
        .collect::<HashSet<_>>();
    let mut changed = true;
    while changed {
        changed = false;
        for node in &node_asset.nodes {
            if node.parent.is_some_and(|parent| removed.contains(&parent))
                && removed.insert(node.id)
            {
                changed = true;
            }
        }
    }
    node_asset.nodes.retain(|node| !removed.contains(&node.id));
}

fn apply_transform_3d_table(
    transform: &mut Option<Transform3DData>,
    delta: &acacia_binary::Table,
) -> Result<(), String> {
    let mut next = transform.clone().unwrap_or_default();
    if let Some(value) = delta.get("position") {
        next.position = toml_f32_array::<3>(value, "transform_3d.position")?;
    }
    if let Some(value) = delta.get("rotation") {
        next.rotation = toml_f32_array::<4>(value, "transform_3d.rotation")?;
    }
    if let Some(value) = delta.get("scale") {
        next.scale = toml_f32_array::<3>(value, "transform_3d.scale")?;
    }
    *transform = Some(next);
    Ok(())
}

fn apply_transform_2d_table(
    transform: &mut Option<Transform2DData>,
    delta: &acacia_binary::Table,
) -> Result<(), String> {
    let mut next = transform.clone().unwrap_or_default();
    if let Some(value) = delta.get("position") {
        next.position = toml_f32_array::<2>(value, "transform_2d.position")?;
    }
    if let Some(value) = delta.get("rotation") {
        next.rotation = toml_f32(value, "transform_2d.rotation")?;
    }
    if let Some(value) = delta.get("scale") {
        next.scale = toml_f32_array::<2>(value, "transform_2d.scale")?;
    }
    *transform = Some(next);
    Ok(())
}

fn toml_f32_array<const N: usize>(
    value: &acacia_binary::Value,
    field: &str,
) -> Result<[f32; N], String> {
    let Some(values) = value.as_array() else {
        return Err(format!("{field} must be an array"));
    };
    if values.len() != N {
        return Err(format!("{field} must have {N} values"));
    }
    let mut out = [0.0; N];
    for (index, value) in values.iter().enumerate() {
        out[index] = toml_f32(value, &format!("{field}[{index}]"))?;
    }
    Ok(out)
}

fn toml_f32(value: &acacia_binary::Value, field: &str) -> Result<f32, String> {
    match value {
        acacia_binary::Value::Float(value) => Ok(*value as f32),
        acacia_binary::Value::Integer(value) => Ok(*value as f32),
        _ => Err(format!("{field} must be a number")),
    }
}
