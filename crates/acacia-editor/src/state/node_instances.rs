use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use acacia_api_desc::DescriptorId;
use acacia_api_manifest::DescriptorManifest;
use acacia_asset::{ImportTarget, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_node::file::{decode_component_fields, try_decode_component_payload};
use acacia_node::{
    NodeDimension, NodeError, NodeFile, NodeInstanceResolver, TransformData2D, expand_instance,
    normalize_node_data_script_fields, normalize_node_file_script_fields,
};
use acacia_script_fields::field_map::{FieldMapResource, load_named_field_map};

use super::failed_loads::FailedLoadQueue;
use super::script_field_defaults::rename_former_script_layer_keys;
use super::{EditorStateError, Node, Revised, ScriptBehaviorEntry};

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
    /// The node_asset's authored component table for this node (pre-merge
    /// baseline), with canonical entries decoded to the editor's name-keyed
    /// form (see [`decode_canonical_components`]).
    pub(super) source_baseline_components: acacia_binary::Table,
    pub(super) source_baseline_scripts: acacia_binary::Table,
    pub(super) source_baseline_refs: acacia_node::SerializedReferenceTable,
    /// Component names whose stored form in the source node file is CANONICAL
    /// (descriptor-id key, stable-field-id `fields` payload — the model
    /// importer's emitter output), mapped to that canonical storage key.
    /// Override deltas for these components must be written back in the same
    /// canonical shape so the engine's instance deep-merge lands them inside
    /// the payload's `fields` table instead of next to it (which would fail
    /// canonical payload decoding on load).
    pub(super) canonical_components: HashMap<String, String>,
    /// The node_asset's authored transform baseline for this node (pre-merge).
    pub(super) source_baseline_dimension: NodeDimension,
    pub(super) source_baseline_position: [f32; 3],
    pub(super) source_baseline_rotation: [f32; 4],
    pub(super) source_baseline_scale: [f32; 3],
    pub(super) source_baseline_transform_2d: Option<TransformData2D>,
    /// The node_asset source path the instance references.
    pub(super) source_path: String,
    /// Why the authored instance root remains as an unexpanded stub. Successful
    /// expanded members have no failure reason.
    pub(super) unexpanded_reason: Option<String>,
}

/// The components each node of a node instance has in its source, which tell
/// an overridden property from an inherited one.
///
/// It shares the state's expansion, so a snapshot of a world with many
/// instances copies none of it.
#[derive(Clone, Debug)]
pub(crate) struct InstanceBaselines(Revised<HashMap<String, ExpansionMeta>>);

impl InstanceBaselines {
    pub(super) fn new(expansion: &Revised<HashMap<String, ExpansionMeta>>) -> Self {
        Self(expansion.clone())
    }

    /// The source components of an expanded node, `None` for a node that
    /// belongs to no instance.
    pub(crate) fn get(&self, node_id: &str) -> Option<&acacia_binary::Table> {
        self.0.get(node_id).map(|meta| &meta.source_baseline_components)
    }
}

/// Only the components count: an expansion that differs in anything else
/// gives the same baselines.
impl PartialEq for InstanceBaselines {
    fn eq(&self, other: &Self) -> bool {
        self.0.revision() == other.0.revision()
            || self.0.len() == other.0.len() && self.0.keys().all(|id| self.get(id) == other.get(id))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ExpansionFailureKind {
    NodeData,
    SourceResolution,
    SubtreeExpansion,
}

impl ExpansionFailureKind {
    pub(super) const fn discriminator(self) -> &'static str {
        match self {
            Self::NodeData => "node-data",
            Self::SourceResolution => "source-resolution",
            Self::SubtreeExpansion => "subtree-expansion",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ExpansionFailure {
    pub(super) node_id: String,
    pub(super) kind: ExpansionFailureKind,
    pub(super) reason: String,
}

impl ExpansionFailure {
    pub(super) fn discriminator(&self) -> String {
        let reason_fingerprint = xxhash_rust::xxh64::xxh64(self.reason.as_bytes(), 0);
        format!("{}-{reason_fingerprint:016x}", self.kind.discriminator())
    }
}

/// Derive a display name for a new node instance from its source path
/// (file stem), falling back to "NodeAsset".
pub(super) fn node_instance_name(node_asset_path: &str) -> String {
    Path::new(node_asset_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("NodeAsset")
        .to_string()
}

/// Resolves node asset `instance` paths to `NodeFile`s for the editor. Consults an
/// in-memory cache first, then reads the node file's source.
///
/// Authored `.acacia` paths parse project TOML. Registered imported primary or
/// fragment paths parse only the exact packed output recorded in the desktop
/// import manifest.
struct EditorResolver<'a> {
    source_resolver: Option<&'a ProjectNodeInstanceSourceResolver>,
    cache: &'a mut HashMap<String, NodeFile>,
    field_map: Option<&'a FieldMapResource>,
    script_behaviors: &'a [ScriptBehaviorEntry],
    /// Where an imported node output that does not decode is reported, for
    /// the import service to import it again from source.
    failed_loads: &'a FailedLoadQueue,
}

pub(super) fn resolve_node_asset(
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
    source_path: &str,
    script_behaviors: &[ScriptBehaviorEntry],
    failed_loads: &FailedLoadQueue,
) -> Result<NodeFile, NodeError> {
    let field_map = load_editor_field_map(project_path)?;
    let source_resolver = open_editor_source_resolver(project_path)?;
    let mut resolver = EditorResolver {
        source_resolver: source_resolver.as_ref(),
        cache,
        field_map: field_map.as_ref(),
        script_behaviors,
        failed_loads,
    };
    resolver.resolve(source_path)
}

impl NodeInstanceResolver for EditorResolver<'_> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        let mut node_file = if let Some(existing) = self.cache.get(source_path) {
            existing.clone()
        } else if let Some(source_resolver) = self.source_resolver {
            let source = source_resolver.resolve(source_path).map_err(NodeError::IO)?;
            match source {
                ResolvedNodeInstanceSource::AuthoredToml(source) => acacia_node::parse_node_file(&source)?,
                ResolvedNodeInstanceSource::ImportedPacked(bytes) => acacia_node::binary::read::read_binary(&bytes)
                    .inspect_err(|error| {
                        if let Some(failed) = source_resolver.failed_load(source_path, error.to_string()) {
                            self.failed_loads.push(failed);
                        }
                    })?,
            }
        } else {
            return Err(NodeError::IO(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("no open project to resolve node asset '{source_path}'"),
            )));
        };
        if let Some(field_map) = self.field_map {
            normalize_node_file_script_fields(&mut node_file, field_map)?;
        }
        for node in &mut node_file.nodes {
            rename_former_script_layer_keys(node, self.script_behaviors)?;
        }
        self.cache.insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

fn open_editor_source_resolver(project_path: &str) -> Result<Option<ProjectNodeInstanceSourceResolver>, NodeError> {
    if project_path.is_empty() {
        return Ok(None);
    }
    ProjectNodeInstanceSourceResolver::open(project_path, ImportTarget::default())
        .map(Some)
        .map_err(NodeError::IO)
}

fn load_editor_field_map(project_path: &str) -> Result<Option<FieldMapResource>, NodeError> {
    if project_path.is_empty() {
        return Ok(None);
    }
    let scripts_dir = acacia_paths::editor_scripts_native_dir(Path::new(project_path));
    if !scripts_dir.join("field_map.bin").exists() && !scripts_dir.join("behavior_manifest.json").exists() {
        return Ok(None);
    }
    load_named_field_map(&scripts_dir).map(Some).map_err(NodeError::IO)
}

pub(super) fn canonicalized_authored_nodes(
    authored: &[Arc<Node>],
    project_path: &str,
) -> Result<Vec<Arc<Node>>, String> {
    let Some(field_map) = load_editor_field_map(project_path).map_err(|error| error.to_string())? else {
        return Ok(authored.to_vec());
    };
    authored
        .iter()
        .map(|node| {
            let mut data = node.to_node_data().map_err(|error| error.to_string())?;
            normalize_node_data_script_fields(&mut data, &field_map).map_err(|error| error.to_string())?;
            Ok(Arc::new(Node::from_node_data(data)))
        })
        .collect()
}

fn is_override_contract_error(error: &NodeError) -> bool {
    matches!(
        error,
        NodeError::DimensionNotOverridable { .. }
            | NodeError::MissingOverrideSchema
            | NodeError::InvalidOverrideSchemaType
            | NodeError::UnknownOverrideSchema(_)
            | NodeError::InvalidOverrideShape { .. }
            | NodeError::InvalidTransformOverride { .. }
            | NodeError::InvalidRootPlacement { .. }
    )
}

fn record_failed_stub(
    node: &Arc<Node>,
    source_path: &str,
    kind: ExpansionFailureKind,
    reason: String,
    expanded: &mut Vec<Arc<Node>>,
    expansion: &mut HashMap<String, ExpansionMeta>,
    failures: &mut Vec<ExpansionFailure>,
) {
    expanded.push(Arc::clone(node));
    expansion.insert(
        node.id.clone(),
        ExpansionMeta {
            instance_root_id: node.id.clone(),
            source_node_key: "self".to_string(),
            source_node_id: node.id.clone(),
            source_baseline_components: node.components.clone(),
            source_baseline_scripts: node.scripts.clone(),
            source_baseline_refs: node.refs.clone(),
            canonical_components: HashMap::new(),
            source_baseline_dimension: node.dimension,
            source_baseline_position: node.position,
            source_baseline_rotation: node.rotation,
            source_baseline_scale: node.scale,
            source_baseline_transform_2d: node.transform_2d.clone(),
            source_path: source_path.to_string(),
            unexpanded_reason: Some(reason.clone()),
        },
    );
    failures.push(ExpansionFailure {
        node_id: node.id.clone(),
        kind,
        reason,
    });
}

/// Decode a node's CANONICAL component entries (descriptor-id key, stable
/// field-id `fields` payload — the model importer's emitter output) into the
/// editor's name-keyed form, using the descriptor manifest. All-or-nothing per
/// component: an entry is rewritten only when its key parses as a
/// [`DescriptorId`], a matching descriptor exists in the manifest, and every
/// stored field id maps to a declared field. Anything else stays verbatim, so
/// the inspector falls back to its raw component rows instead of showing
/// half-decoded state. Returns the decoded component names mapped to the
/// canonical storage key they came from (override-write provenance).
fn decode_canonical_components(
    components: &mut acacia_binary::Table,
    manifest: Option<&DescriptorManifest>,
) -> HashMap<String, String> {
    let Some(manifest) = manifest else {
        return HashMap::new();
    };
    let mut decoded_entries = Vec::new();
    for (key, value) in components.iter() {
        let Ok(descriptor_id) = key.parse::<DescriptorId>() else {
            continue;
        };
        let Some(descriptor) = manifest
            .components
            .iter()
            .find(|descriptor| descriptor.id == descriptor_id)
        else {
            continue;
        };
        let Ok(payload) = try_decode_component_payload(key, value) else {
            continue;
        };
        let Ok(mut fields) = decode_component_fields(descriptor, &payload.fields) else {
            continue;
        };
        acacia_node::set_component_table_enabled(&mut fields, payload.enabled);
        decoded_entries.push((key.clone(), descriptor.name.clone(), fields));
    }
    let mut provenance = HashMap::new();
    for (storage_key, name, fields) in decoded_entries {
        components.remove(&storage_key);
        components.insert(name.clone(), acacia_binary::Value::Table(fields));
        provenance.insert(name, storage_key);
    }
    provenance
}

/// The result of expanding a world's node instances: the flat node view, the
/// per-expanded-node override provenance, and every instance that could not be
/// expanded.
pub(super) struct Expansion {
    pub(super) nodes: Vec<Arc<Node>>,
    pub(super) meta: HashMap<String, ExpansionMeta>,
    pub(super) failures: Vec<ExpansionFailure>,
}

/// Expand any node_asset-instance nodes in `authored` into a flat node view and the
/// per-expanded-node override provenance. Plain nodes pass through unchanged,
/// and `None` says `authored` holds no instance: its flat view is `authored`
/// itself, which the caller shows without a copy from here.
/// Canonical component entries on expanded members and baselines are decoded to
/// the editor's name-keyed form against `manifest` (see
/// [`decode_canonical_components`]); the resolver cache keeps the raw source
/// files so Apply and engine-parity paths merge against the authored bytes.
pub(super) fn build_expansion(
    authored: &[Arc<Node>],
    project_path: &str,
    cache: &mut HashMap<String, NodeFile>,
    manifest: Option<&DescriptorManifest>,
    script_behaviors: &[ScriptBehaviorEntry],
    failed_loads: &FailedLoadQueue,
) -> Result<Option<Expansion>, NodeError> {
    if authored.iter().all(|node| node.instance.is_none()) {
        return Ok(None);
    }
    let field_map = load_editor_field_map(project_path)?;
    let source_resolver = open_editor_source_resolver(project_path)?;

    let mut expanded = Vec::with_capacity(authored.len());
    let mut expansion = HashMap::new();
    let mut failures = Vec::new();

    for node in authored {
        let Some(path) = node.instance.clone() else {
            expanded.push(Arc::clone(node));
            continue;
        };
        let mut node_data = match node.to_node_data() {
            Ok(node_data) => node_data,
            Err(EditorStateError::InvalidNodeInstanceOverrides { source, .. }) => {
                return Err(source);
            }
            Err(error) => {
                record_failed_stub(
                    node,
                    &path,
                    ExpansionFailureKind::NodeData,
                    error.to_string(),
                    &mut expanded,
                    &mut expansion,
                    &mut failures,
                );
                continue;
            }
        };
        if let Some(field_map) = field_map.as_ref() {
            normalize_node_data_script_fields(&mut node_data, field_map)?;
        }
        rename_former_script_layer_keys(&mut node_data, script_behaviors)?;
        let node_asset = {
            let mut resolver = EditorResolver {
                source_resolver: source_resolver.as_ref(),
                cache: &mut *cache,
                field_map: field_map.as_ref(),
                script_behaviors,
                failed_loads,
            };
            match resolver.resolve(&path) {
                Ok(node_asset) => node_asset,
                Err(error @ NodeError::ScriptFieldNormalization { .. }) => return Err(error),
                Err(error) if is_override_contract_error(&error) => return Err(error),
                Err(error) => {
                    record_failed_stub(
                        node,
                        &path,
                        ExpansionFailureKind::SourceResolution,
                        error.to_string(),
                        &mut expanded,
                        &mut expansion,
                        &mut failures,
                    );
                    continue;
                }
            }
        };
        let mut subtree = {
            let mut resolver = EditorResolver {
                source_resolver: source_resolver.as_ref(),
                cache: &mut *cache,
                field_map: field_map.as_ref(),
                script_behaviors,
                failed_loads,
            };
            let mut guard = HashSet::new();
            match expand_instance(&node_data, &node_asset, &mut resolver, &mut guard) {
                Ok(subtree) => subtree,
                Err(error @ NodeError::ScriptFieldNormalization { .. }) => return Err(error),
                Err(error) if is_override_contract_error(&error) => return Err(error),
                Err(error) => {
                    record_failed_stub(
                        node,
                        &path,
                        ExpansionFailureKind::SubtreeExpansion,
                        error.to_string(),
                        &mut expanded,
                        &mut expansion,
                        &mut failures,
                    );
                    continue;
                }
            }
        };
        // Decode each expanded member's canonical component entries before
        // wrapping them as editor nodes, remembering which names came from
        // canonical storage so override deltas can be written back in the
        // same canonical shape.
        let mut member_nodes = Vec::with_capacity(subtree.nodes.len());
        let mut member_provenance: HashMap<String, HashMap<String, String>> = HashMap::new();
        for mut expanded_node in std::mem::take(&mut subtree.nodes) {
            let provenance = decode_canonical_components(&mut expanded_node.components, manifest);
            if !provenance.is_empty() {
                member_provenance.insert(expanded_node.id.to_string(), provenance);
            }
            member_nodes.push(Arc::new(Node::from_node_data(expanded_node)));
        }
        for member in &subtree.meta {
            let baseline_node = cache.get(&member.source_path).and_then(|file| {
                file.nodes
                    .iter()
                    .find(|n| n.id == member.source_node_id)
                    .cloned()
                    .map(Node::from_node_data)
            });
            let mut baseline_components = baseline_node
                .as_ref()
                .map(|node| node.components.clone())
                .unwrap_or_default();
            let baseline_scripts = baseline_node
                .as_ref()
                .map(|node| node.scripts.clone())
                .unwrap_or_default();
            let baseline_refs = baseline_node.as_ref().map(|node| node.refs.clone()).unwrap_or_default();
            let mut canonical_components = decode_canonical_components(&mut baseline_components, manifest);
            if let Some(extra) = member_provenance.get(&member.expanded_id.to_string()) {
                for (name, storage_key) in extra {
                    canonical_components
                        .entry(name.clone())
                        .or_insert_with(|| storage_key.clone());
                }
            }
            let baseline_dimension = baseline_node.as_ref().map(Node::dimension).unwrap_or(NodeDimension::D3);
            let baseline_position = baseline_node
                .as_ref()
                .map(|node| node.position)
                .unwrap_or([0.0, 0.0, 0.0]);
            let baseline_rotation = baseline_node
                .as_ref()
                .map(|node| node.rotation)
                .unwrap_or([0.0, 0.0, 0.0, 1.0]);
            let baseline_scale = baseline_node.as_ref().map(|node| node.scale).unwrap_or([1.0, 1.0, 1.0]);
            let baseline_transform_2d = baseline_node.as_ref().and_then(|node| node.transform_2d.clone());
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
                    canonical_components,
                    source_baseline_dimension: baseline_dimension,
                    source_baseline_position: baseline_position,
                    source_baseline_rotation: baseline_rotation,
                    source_baseline_scale: baseline_scale,
                    source_baseline_transform_2d: baseline_transform_2d,
                    source_path: path.clone(),
                    unexpanded_reason: None,
                },
            );
        }
        expanded.append(&mut member_nodes);
    }

    Ok(Some(Expansion {
        nodes: expanded,
        meta: expansion,
        failures,
    }))
}

#[cfg(test)]
#[path = "../tests/state/node_instances/mod.rs"]
mod tests;
