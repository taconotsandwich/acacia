use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_node::{
    expand_instance, NodeDimension, NodeError, NodeFile, NodeInstanceResolver, Transform2DData,
    Transform3DData,
};
use uuid::Uuid;

use super::Node;

/// Provenance for one expanded node_asset-instance node, keyed by the expanded
/// node id. Used by the inspector to compute per-field override status and by
/// the override-edit path to route deltas back onto the authored instance root.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ExpansionMeta {
    /// Authored instance-root node id that owns this expanded node.
    pub(super) instance_root_id: String,
    /// `"self"` for the instance root, else the node_asset-internal node UUID string.
    pub(super) source_node_key: String,
    /// NodeAsset-internal node UUID string, including the root. Transform deltas
    /// target the concrete source node rather than the root component shortcut.
    pub(super) source_node_id: String,
    /// The node_asset's authored component table for this node (pre-merge baseline).
    pub(super) source_baseline_components: toml::Table,
    /// The node_asset's authored transform baseline for this node (pre-merge).
    pub(super) source_baseline_dimension: NodeDimension,
    pub(super) source_baseline_position: [f32; 3],
    pub(super) source_baseline_rotation: [f32; 4],
    pub(super) source_baseline_scale: [f32; 3],
    pub(super) source_baseline_transform_2d: Option<Transform2DData>,
    /// The node_asset source path the instance references.
    pub(super) source_path: String,
}

/// Derive a display name for a new node instance from its source path
/// (file stem), falling back to "NodeAsset".
pub(super) fn node_instance_name(node_asset_path: &str) -> String {
    let trimmed = strip_instance_scheme(node_asset_path);
    Path::new(&trimmed)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("NodeAsset")
        .to_string()
}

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

/// Resolves node asset `instance` paths to `NodeFile`s for the editor. Consults an
/// in-memory cache first, then reads from the project directory.
struct EditorResolver<'a> {
    project_path: &'a str,
    cache: &'a mut HashMap<String, NodeFile>,
}

pub(super) fn resolve_node_asset(
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
    source_path: &str,
) -> Result<NodeFile, NodeError> {
    let mut resolver = EditorResolver {
        project_path,
        cache,
    };
    resolver.resolve(source_path)
}

impl NodeInstanceResolver for EditorResolver<'_> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        if self.project_path.is_empty() {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no open project to resolve node asset '{source_path}'"),
            )));
        }
        let relative = strip_instance_scheme(source_path);
        let path = Path::new(self.project_path).join(relative);
        let content = std::fs::read_to_string(&path).map_err(NodeError::Io)?;
        let node_file: NodeFile = toml::from_str(&content)?;
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

fn strip_instance_scheme(path: &str) -> String {
    path.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(path)
        .trim_start_matches('/')
        .to_string()
}

/// Expand any node_asset-instance nodes in `authored` into a flat node view and the
/// per-expanded-node override provenance. Plain nodes pass through unchanged.
pub(super) fn build_expansion(
    authored: &[Node],
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
) -> (Vec<Node>, HashMap<String, ExpansionMeta>) {
    if authored.iter().all(|node| node.instance.is_none()) {
        return (authored.to_vec(), HashMap::new());
    }

    let mut expanded = Vec::with_capacity(authored.len());
    let mut expansion = HashMap::new();

    for node in authored {
        let Some(path) = node.instance.clone() else {
            expanded.push(node.clone());
            continue;
        };
        let Ok(node_data) = node.to_node_data() else {
            expanded.push(node.clone());
            continue;
        };
        let node_asset = {
            let mut resolver = EditorResolver {
                project_path,
                cache: &mut *cache,
            };
            match resolver.resolve(&path) {
                Ok(node_asset) => node_asset,
                Err(_) => {
                    expanded.push(node.clone());
                    continue;
                }
            }
        };
        let node_asset_version = node_asset.header.format_version;
        let subtree = {
            let mut resolver = EditorResolver {
                project_path,
                cache: &mut *cache,
            };
            let mut guard = HashSet::new();
            match expand_instance(&node_data, &node_asset, &mut resolver, &mut guard) {
                Ok(subtree) => subtree,
                Err(_) => {
                    expanded.push(node.clone());
                    continue;
                }
            }
        };
        for member in &subtree.meta {
            let baseline_node = cache.get(&member.source_path).and_then(|file| {
                let version = file.header.format_version;
                file.nodes
                    .iter()
                    .find(|n| n.id == member.source_node_id)
                    .cloned()
                    .map(|node| Node::from_node_data(node, version))
            });
            let baseline_components = baseline_node
                .as_ref()
                .map(|node| node.components.clone())
                .unwrap_or_default();
            let baseline_dimension = baseline_node
                .as_ref()
                .map(Node::dimension)
                .unwrap_or(NodeDimension::D3);
            let baseline_position = baseline_node
                .as_ref()
                .map(|node| node.position)
                .unwrap_or([0.0, 0.0, 0.0]);
            let baseline_rotation = baseline_node
                .as_ref()
                .map(|node| node.rotation)
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let baseline_scale = baseline_node
                .as_ref()
                .map(|node| node.scale)
                .unwrap_or([1.0, 1.0, 1.0]);
            let baseline_transform_2d = baseline_node
                .as_ref()
                .and_then(|node| node.transform_2d.clone());
            let is_root = member.expanded_id == node_data.id;
            expansion.insert(
                member.expanded_id.to_string(),
                ExpansionMeta {
                    instance_root_id: node.id.clone(),
                    source_node_key: if is_root {
                        "self".to_string()
                    } else {
                        member.source_node_id.to_string()
                    },
                    source_node_id: member.source_node_id.to_string(),
                    source_baseline_components: baseline_components,
                    source_baseline_dimension: baseline_dimension,
                    source_baseline_position: baseline_position,
                    source_baseline_rotation: baseline_rotation,
                    source_baseline_scale: baseline_scale,
                    source_baseline_transform_2d: baseline_transform_2d,
                    source_path: path.clone(),
                },
            );
        }
        for expanded_node in subtree.nodes {
            expanded.push(Node::from_node_data(expanded_node, node_asset_version));
        }
    }

    (expanded, expansion)
}
