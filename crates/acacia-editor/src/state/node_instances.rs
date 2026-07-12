use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_node::{
    canonicalize_node_data_script_aliases, canonicalize_node_file_script_aliases, expand_instance,
    NodeDimension, NodeError, NodeFile, NodeInstanceResolver, Transform2DData,
};
use acacia_scripting_core::field_map::{load_named_field_map, FieldMapResource};

use super::{Node, NODE_FILE_FORMAT_VERSION};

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
    pub(super) source_baseline_scripts: toml::Table,
    pub(super) source_baseline_refs: acacia_node::SerializedReferenceTable,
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

/// Resolves node asset `instance` paths to `NodeFile`s for the editor. Consults an
/// in-memory cache first, then reads from the project directory.
struct EditorResolver<'a> {
    project_path: &'a str,
    cache: &'a mut HashMap<String, NodeFile>,
    field_map: Option<&'a FieldMapResource>,
}

pub(super) fn resolve_node_asset(
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
    source_path: &str,
) -> Result<NodeFile, NodeError> {
    let field_map = load_editor_field_map(project_path)?;
    let mut resolver = EditorResolver {
        project_path,
        cache,
        field_map: field_map.as_ref(),
    };
    resolver.resolve(source_path)
}

impl NodeInstanceResolver for EditorResolver<'_> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        let mut node_file = if let Some(existing) = self.cache.get(source_path) {
            existing.clone()
        } else if self.project_path.is_empty() {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no open project to resolve node asset '{source_path}'"),
            )));
        } else {
            let relative = strip_instance_scheme(source_path);
            let path = Path::new(self.project_path).join(relative);
            let content = std::fs::read_to_string(&path).map_err(NodeError::Io)?;
            toml::from_str(&content)?
        };
        if let Some(field_map) = self.field_map {
            canonicalize_node_file_script_aliases(&mut node_file, field_map)?;
        }
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

fn load_editor_field_map(project_path: &str) -> Result<Option<FieldMapResource>, NodeError> {
    if project_path.is_empty() {
        return Ok(None);
    }
    let scripts_dir = Path::new(project_path).join("build/editor/debug/scripts-native");
    if !scripts_dir.join("field_map.bin").exists()
        && !scripts_dir.join("behavior_manifest.json").exists()
    {
        return Ok(None);
    }
    load_named_field_map(&scripts_dir)
        .map(Some)
        .map_err(NodeError::Io)
}

pub(super) fn canonicalized_authored_nodes(
    authored: &[Node],
    project_path: &str,
) -> Result<Vec<Node>, String> {
    let Some(field_map) = load_editor_field_map(project_path).map_err(|error| error.to_string())?
    else {
        return Ok(authored.to_vec());
    };
    authored
        .iter()
        .map(|node| {
            let mut data = node.to_node_data().map_err(|error| error.to_string())?;
            canonicalize_node_data_script_aliases(&mut data, &field_map)
                .map_err(|error| error.to_string())?;
            Ok(Node::from_node_data(data, NODE_FILE_FORMAT_VERSION))
        })
        .collect()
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
) -> Result<(Vec<Node>, HashMap<String, ExpansionMeta>), NodeError> {
    if authored.iter().all(|node| node.instance.is_none()) {
        return Ok((authored.to_vec(), HashMap::new()));
    }
    let field_map = load_editor_field_map(project_path)?;

    let mut expanded = Vec::with_capacity(authored.len());
    let mut expansion = HashMap::new();

    for node in authored {
        let Some(path) = node.instance.clone() else {
            expanded.push(node.clone());
            continue;
        };
        let Ok(mut node_data) = node.to_node_data() else {
            expanded.push(node.clone());
            continue;
        };
        if let Some(field_map) = field_map.as_ref() {
            canonicalize_node_data_script_aliases(&mut node_data, field_map)?;
        }
        let node_asset = {
            let mut resolver = EditorResolver {
                project_path,
                cache: &mut *cache,
                field_map: field_map.as_ref(),
            };
            match resolver.resolve(&path) {
                Ok(node_asset) => node_asset,
                Err(error @ NodeError::ScriptFieldAlias { .. }) => return Err(error),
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
                field_map: field_map.as_ref(),
            };
            let mut guard = HashSet::new();
            match expand_instance(&node_data, &node_asset, &mut resolver, &mut guard) {
                Ok(subtree) => subtree,
                Err(error @ NodeError::ScriptFieldAlias { .. }) => return Err(error),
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
            let baseline_scripts = baseline_node
                .as_ref()
                .map(|node| node.scripts.clone())
                .unwrap_or_default();
            let baseline_refs = baseline_node
                .as_ref()
                .map(|node| node.refs.clone())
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
                    source_baseline_scripts: baseline_scripts,
                    source_baseline_refs: baseline_refs,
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

    Ok((expanded, expansion))
}
