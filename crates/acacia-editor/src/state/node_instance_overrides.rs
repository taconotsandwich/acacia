use std::collections::HashSet;

use acacia_node::{NodeFile, Transform2DData, Transform3DData};
use uuid::Uuid;

/// Get or replace `parent[key]` with a table, returning a mutable reference.
fn ensure_table<'a>(parent: &'a mut toml::Table, key: &str) -> &'a mut toml::Table {
    let entry = parent
        .entry(key.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if !entry.is_table() {
        *entry = toml::Value::Table(toml::Table::new());
    }
    entry.as_table_mut().expect("entry coerced to table")
}

/// Navigate to (creating) the `components` table for `node_key` inside an
/// instance `overrides` delta (`"self"` => root level, else `nodes.<uuid>`).
fn override_components_table<'a>(
    overrides: &'a mut toml::Table,
    node_key: &str,
) -> &'a mut toml::Table {
    if node_key == "self" {
        ensure_table(overrides, "components")
    } else {
        let nodes = ensure_table(overrides, "nodes");
        let node = ensure_table(nodes, node_key);
        ensure_table(node, "components")
    }
}

pub(super) fn set_override_field(
    overrides: &mut toml::Table,
    node_key: &str,
    component: &str,
    field: &str,
    value: toml::Value,
) {
    let components = override_components_table(overrides, node_key);
    let component_table = ensure_table(components, component);
    component_table.insert(field.to_string(), value);
}

pub(super) fn set_override_transform(
    overrides: &mut toml::Table,
    node_key: &str,
    transform_key: &str,
    value: toml::Table,
) {
    let nodes = ensure_table(overrides, "nodes");
    let node = ensure_table(nodes, node_key);
    node.insert(transform_key.to_string(), toml::Value::Table(value));
}

pub(super) fn remove_override_transform(
    overrides: &mut toml::Table,
    node_key: &str,
    transform_key: &str,
) {
    let Some(node) = overrides
        .get_mut("nodes")
        .and_then(toml::Value::as_table_mut)
        .and_then(|nodes| nodes.get_mut(node_key))
        .and_then(toml::Value::as_table_mut)
    else {
        return;
    };
    node.remove(transform_key);
}

fn toml_f32_array_value<const N: usize>(values: [f32; N]) -> toml::Value {
    toml::Value::Array(
        values
            .into_iter()
            .map(|value| toml::Value::Float(value as f64))
            .collect(),
    )
}

pub(super) fn transform_3d_override_table(
    position: [f32; 3],
    rotation: [f32; 4],
    scale: [f32; 3],
) -> toml::Table {
    let mut table = toml::Table::new();
    table.insert("position".to_string(), toml_f32_array_value(position));
    table.insert("rotation".to_string(), toml_f32_array_value(rotation));
    table.insert("scale".to_string(), toml_f32_array_value(scale));
    table
}

pub(super) fn transform_2d_override_table(transform: &Transform2DData) -> toml::Table {
    let mut table = toml::Table::new();
    table.insert(
        "position".to_string(),
        toml_f32_array_value(transform.position),
    );
    table.insert(
        "rotation".to_string(),
        toml::Value::Float(transform.rotation as f64),
    );
    table.insert("scale".to_string(), toml_f32_array_value(transform.scale));
    table
}

pub(super) fn remove_override_field(
    overrides: &mut toml::Table,
    node_key: &str,
    component: &str,
    field: &str,
) {
    let components = if node_key == "self" {
        overrides
            .get_mut("components")
            .and_then(toml::Value::as_table_mut)
    } else {
        overrides
            .get_mut("nodes")
            .and_then(toml::Value::as_table_mut)
            .and_then(|nodes| nodes.get_mut(node_key))
            .and_then(toml::Value::as_table_mut)
            .and_then(|node| node.get_mut("components"))
            .and_then(toml::Value::as_table_mut)
    };
    if let Some(components) = components {
        if let Some(component_table) = components
            .get_mut(component)
            .and_then(toml::Value::as_table_mut)
        {
            component_table.remove(field);
            if component_table.is_empty() {
                components.remove(component);
            }
        }
    }
}

/// Drop empty `components` / `nodes.<uuid>` / `nodes` containers so the saved
/// delta stays minimal.
pub(super) fn prune_overrides(overrides: &mut toml::Table) {
    if overrides
        .get("components")
        .and_then(toml::Value::as_table)
        .is_some_and(toml::Table::is_empty)
    {
        overrides.remove("components");
    }
    if let Some(nodes) = overrides
        .get_mut("nodes")
        .and_then(toml::Value::as_table_mut)
    {
        nodes.retain(|_, value| {
            let Some(node) = value.as_table_mut() else {
                return true;
            };
            if node
                .get("components")
                .and_then(toml::Value::as_table)
                .is_some_and(toml::Table::is_empty)
            {
                node.remove("components");
            }
            !node.is_empty()
        });
        if nodes.is_empty() {
            overrides.remove("nodes");
        }
    }
}

pub(super) fn apply_node_asset_overrides_to_node_file(
    node_asset: &mut NodeFile,
    overrides: &toml::Table,
) -> Result<(), String> {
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

    if let Some(components) = overrides.get("components").and_then(toml::Value::as_table) {
        if let Some(root) = node_asset.nodes.iter_mut().find(|node| node.id == *root_id) {
            merge_toml_table(&mut root.components, components);
        }
    }
    if let Some(scripts) = overrides.get("scripts").and_then(toml::Value::as_table) {
        if let Some(root) = node_asset.nodes.iter_mut().find(|node| node.id == *root_id) {
            merge_toml_table(&mut root.scripts, scripts);
        }
    }

    if let Some(nodes) = overrides.get("nodes").and_then(toml::Value::as_table) {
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
            if let Some(components) = delta.get("components").and_then(toml::Value::as_table) {
                merge_toml_table(&mut node.components, components);
            }
            if let Some(scripts) = delta.get("scripts").and_then(toml::Value::as_table) {
                merge_toml_table(&mut node.scripts, scripts);
            }
            if let Some(transform) = delta.get("transform_3d").and_then(toml::Value::as_table) {
                apply_transform_3d_table(&mut node.transform_3d, transform)?;
            }
            if let Some(transform) = delta.get("transform_2d").and_then(toml::Value::as_table) {
                apply_transform_2d_table(&mut node.transform_2d, transform)?;
            }
        }
    }

    if let Some(structural) = overrides.get("structural").and_then(toml::Value::as_table) {
        apply_removed_components(node_asset, *root_id, structural);
        apply_removed_nodes(node_asset, structural);
    }

    Ok(())
}

fn merge_toml_table(target: &mut toml::Table, delta: &toml::Table) {
    for (key, value) in delta {
        match (target.get_mut(key), value) {
            (Some(toml::Value::Table(target_table)), toml::Value::Table(delta_table)) => {
                merge_toml_table(target_table, delta_table);
            }
            _ => {
                target.insert(key.clone(), value.clone());
            }
        }
    }
}

fn apply_removed_components(node_asset: &mut NodeFile, root_id: Uuid, structural: &toml::Table) {
    let Some(removed) = structural
        .get("removed_components")
        .and_then(toml::Value::as_table)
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
        for component in components.iter().filter_map(toml::Value::as_str) {
            node.components.remove(component);
        }
    }
}

fn apply_removed_nodes(node_asset: &mut NodeFile, structural: &toml::Table) {
    let Some(removed) = structural
        .get("removed_nodes")
        .and_then(toml::Value::as_array)
    else {
        return;
    };
    let mut removed = removed
        .iter()
        .filter_map(toml::Value::as_str)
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
    delta: &toml::Table,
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
    delta: &toml::Table,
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

fn toml_f32_array<const N: usize>(value: &toml::Value, field: &str) -> Result<[f32; N], String> {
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

fn toml_f32(value: &toml::Value, field: &str) -> Result<f32, String> {
    match value {
        toml::Value::Float(value) => Ok(*value as f32),
        toml::Value::Integer(value) => Ok(*value as f32),
        _ => Err(format!("{field} must be a number")),
    }
}
