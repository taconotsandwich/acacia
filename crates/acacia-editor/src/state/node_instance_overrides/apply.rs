use acacia_node::node_instance::OverrideDelta;
use acacia_node::{NodeFile, TransformData2D, TransformData3D};
use std::collections::HashSet;
use uuid::Uuid;

pub(in crate::state) fn apply_node_asset_overrides_to_node_file(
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
    transform: &mut Option<TransformData3D>,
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
    if delta.contains_key(acacia_node::COMPONENT_METADATA_TABLE) {
        acacia_node::file::validate_component_table_metadata(delta).map_err(str::to_string)?;
        next.metadata.enabled = acacia_node::component_table_enabled(delta);
    }
    *transform = Some(next);
    Ok(())
}

fn apply_transform_2d_table(
    transform: &mut Option<TransformData2D>,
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
    if delta.contains_key(acacia_node::COMPONENT_METADATA_TABLE) {
        acacia_node::file::validate_component_table_metadata(delta).map_err(str::to_string)?;
        next.metadata.enabled = acacia_node::component_table_enabled(delta);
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
