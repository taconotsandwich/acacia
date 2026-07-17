//! Node asset instance expansion and per-property override merging.
//!
//! A world document persists a source instance as a single node carrying
//! `instance = <source path>` plus an `overrides` delta table; the source's
//! descendant structure lives in the source [`NodeFile`] and is materialized
//! here at load time. The same merge core is used by the runtime loader
//! ([`crate::load`]) and by the editor preview, so the two cannot drift.
//!
//! ## Override-delta schema (lives only on the instance-root node's `overrides`)
//!
//! ```toml
//! [node.overrides]
//! schema = 1                       # optional; absent => 1
//!
//! [node.overrides.components.Health]      # root component field deltas
//! max_hp = 50
//!
//! [node.overrides.scripts.EnemyAI]        # root script field deltas
//! speed = 9.0
//!
//! # nested descendant deltas, keyed by the SOURCE-NODE-ASSET node UUID:
//! [node.overrides.nodes."1111...-0002".components.Health]
//! max_hp = 25
//! [node.overrides.nodes."1111...-0002".transform_3d]
//! position = [0.0, 2.0, 0.0]
//!
//! [node.overrides.structural]
//! removed_components = { "self" = ["Speed"] }   # node-key -> [friendly component names]
//! removed_nodes = ["1111...-0003"]              # source-internal node UUIDs to drop
//! # added_nodes = [ <full NodeData tables> ]    # extra children authored on the instance
//! ```
//!
//! The instance-root's own placement transform is the root's authored
//! `transform_3d`/`transform_2d` (no separate root transform delta is read);
//! descendant transform overrides use `nodes.<uuid>.transform_3d`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Component, Path, PathBuf};

use uuid::Uuid;

#[cfg(feature = "scripting")]
use acacia_scripting_core::field_map::{canonicalize_authored_script_table, FieldMapResource};

use crate::error::NodeError;
use crate::file::{NodeData, NodeFile, Transform2DData, Transform3DData};
use crate::load::{resolve_added_node_dimension, topological_sort};
use crate::plugin::NodeDimension;

/// Node-key alias for the instance root inside the `structural` maps.
pub const SELF_KEY: &str = "self";

/// The `::` token that separates a native (Rust) script name's crate and type
/// segments (`<crate>::<Type>`). Managed (C#) names use a `.` instead.
const NATIVE_SCRIPT_SEPARATOR: &str = "::";

/// Language discriminator for a script-entry name.
///
/// A script table key is authored as either a native (Rust) name or a managed
/// (C#) name, and the two front-ends key the shared identity hash space with
/// disjoint separators. This is airtight in both directions:
///
/// - **Native (Rust)** names are validated by `acacia_script_rs::identity` to be
///   exactly two `::`-separated Rust-identifier segments (`<crate>::<Type>`),
///   and that validator *rejects* any name containing the C# `.` separator. So a
///   valid native name always contains `::`.
/// - **Managed (C#)** names are the reflected `Type.FullName`, whose segments are
///   `.`-joined identifiers; a C# type full name can never contain `::`.
///
/// Hence "contains `::`" cleanly partitions native from managed names, and this
/// crate can route the two without depending on the higher-level script crates.
pub fn is_native_script_name(name: &str) -> bool {
    name.contains(NATIVE_SCRIPT_SEPARATOR)
}

/// Resolves a source `source_path` to its [`NodeFile`]. Keeps `acacia-node`
/// free of any filesystem / asset-system dependency: callers supply the lookup.
pub trait NodeInstanceResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError>;
}

/// Expands every node instance in a project-authored world document.
///
/// Instance paths are project-relative paths. They must stay inside
/// `project_root`; the resolver does not search alternate folders.
pub fn expand_project_node_instances(
    node_file: NodeFile,
    project_root: &Path,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    if !node_file.nodes.iter().any(|node| node.instance.is_some()) {
        return Ok((node_file, Vec::new()));
    }

    let mut resolver = ProjectNodeInstanceResolver::new(project_root);
    expand_all_instances(node_file, &mut resolver)
}

/// Canonicalize every authored script layer before expanding project-relative
/// instances. The root file, each resolver-loaded source, every root/descendant
/// override, and every structurally-added node are normalized independently so
/// alias ambiguity is detected before any deep merge.
#[cfg(feature = "scripting")]
pub fn expand_project_node_instances_with_field_map(
    node_file: NodeFile,
    project_root: &Path,
    field_map: &FieldMapResource,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    let resolver = ProjectNodeInstanceResolver::new(project_root);
    let mut resolver = CanonicalizingResolver {
        inner: resolver,
        field_map,
    };
    let mut node_file = node_file;
    canonicalize_node_file_script_aliases(&mut node_file, field_map)?;
    expand_all_instances(node_file, &mut resolver)
}

/// Canonicalize all script tables and all independently-authored override
/// layers in a raw node file. Unknown script names and unrelated keys are
/// preserved verbatim.
#[cfg(feature = "scripting")]
pub fn canonicalize_node_file_script_aliases(
    node_file: &mut NodeFile,
    field_map: &FieldMapResource,
) -> Result<(), NodeError> {
    for node in &mut node_file.nodes {
        canonicalize_node_data_script_aliases(node, field_map)?;
    }
    Ok(())
}

/// Canonicalize a single node's authored script table and each independent
/// override or structurally-added-node layer beneath it.
#[cfg(feature = "scripting")]
pub fn canonicalize_node_data_script_aliases(
    node: &mut NodeData,
    field_map: &FieldMapResource,
) -> Result<(), NodeError> {
    canonicalize_script_collection(&mut node.scripts, field_map)?;
    if let Some(overrides) = node.overrides.as_mut() {
        canonicalize_override_layers(overrides, field_map)?;
    }
    Ok(())
}

#[cfg(feature = "scripting")]
pub fn expand_all_instances_with_field_map(
    mut node_file: NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    field_map: &FieldMapResource,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    canonicalize_node_file_script_aliases(&mut node_file, field_map)?;
    let mut resolver = CanonicalizingResolver {
        inner: resolver,
        field_map,
    };
    expand_all_instances(node_file, &mut resolver)
}

#[cfg(feature = "scripting")]
fn canonicalize_script_collection(
    scripts: &mut toml::Table,
    field_map: &FieldMapResource,
) -> Result<(), NodeError> {
    let mut normalized_scripts = toml::Table::new();
    for (authored_name, value) in scripts.iter() {
        let canonical_name = field_map
            .canonical_name_for_authored(authored_name)
            .unwrap_or(authored_name);
        if normalized_scripts.contains_key(canonical_name) {
            return Err(NodeError::ScriptFieldAlias {
                script: canonical_name.to_owned(),
                message: format!(
                    "script type appears more than once through canonical and historical names; conflicting authored name {authored_name:?}"
                ),
            });
        }

        let mut value = value.clone();
        if let (Some(entry), Some(table)) =
            (field_map.get_by_name(canonical_name), value.as_table())
        {
            let normalized =
                canonicalize_authored_script_table(table, entry).map_err(|message| {
                    NodeError::ScriptFieldAlias {
                        script: canonical_name.to_owned(),
                        message,
                    }
                })?;
            value = toml::Value::Table(normalized);
        }
        normalized_scripts.insert(canonical_name.to_owned(), value);
    }
    *scripts = normalized_scripts;
    Ok(())
}

#[cfg(feature = "scripting")]
fn canonicalize_override_layers(
    overrides: &mut toml::Table,
    field_map: &FieldMapResource,
) -> Result<(), NodeError> {
    if let Some(scripts) = overrides
        .get_mut("scripts")
        .and_then(toml::Value::as_table_mut)
    {
        canonicalize_script_collection(scripts, field_map)?;
    }
    if let Some(nodes) = overrides
        .get_mut("nodes")
        .and_then(toml::Value::as_table_mut)
    {
        for node_override in nodes
            .iter_mut()
            .filter_map(|(_, value)| value.as_table_mut())
        {
            if let Some(scripts) = node_override
                .get_mut("scripts")
                .and_then(toml::Value::as_table_mut)
            {
                canonicalize_script_collection(scripts, field_map)?;
            }
        }
    }
    if let Some(added_nodes) = overrides
        .get_mut("structural")
        .and_then(toml::Value::as_table_mut)
        .and_then(|structural| structural.get_mut("added_nodes"))
        .and_then(toml::Value::as_array_mut)
    {
        for added in added_nodes.iter_mut().filter_map(toml::Value::as_table_mut) {
            if let Some(scripts) = added.get_mut("scripts").and_then(toml::Value::as_table_mut) {
                canonicalize_script_collection(scripts, field_map)?;
            }
            if let Some(overrides) = added
                .get_mut("overrides")
                .and_then(toml::Value::as_table_mut)
            {
                canonicalize_override_layers(overrides, field_map)?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "scripting")]
struct CanonicalizingResolver<'a, R> {
    inner: R,
    field_map: &'a FieldMapResource,
}

#[cfg(feature = "scripting")]
impl<R: NodeInstanceResolver> NodeInstanceResolver for CanonicalizingResolver<'_, R> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        let mut source = self.inner.resolve(source_path)?;
        canonicalize_node_file_script_aliases(&mut source, self.field_map)?;
        Ok(source)
    }
}

#[cfg(feature = "scripting")]
impl NodeInstanceResolver for CanonicalizingResolver<'_, &mut dyn NodeInstanceResolver> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        let mut source = self.inner.resolve(source_path)?;
        canonicalize_node_file_script_aliases(&mut source, self.field_map)?;
        Ok(source)
    }
}

struct ProjectNodeInstanceResolver {
    project_root: PathBuf,
    cache: HashMap<String, NodeFile>,
}

impl ProjectNodeInstanceResolver {
    fn new(project_root: &Path) -> Self {
        Self {
            project_root: project_root.to_path_buf(),
            cache: HashMap::new(),
        }
    }

    fn source_path(&self, source_path: &str) -> Result<PathBuf, NodeError> {
        let relative = Path::new(source_path);
        if relative.is_absolute()
            || relative
                .components()
                .any(|component| matches!(component, Component::ParentDir))
        {
            return Err(NodeError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!("instance path '{source_path}' must be project-relative"),
            )));
        }
        Ok(self.project_root.join(relative))
    }
}

impl NodeInstanceResolver for ProjectNodeInstanceResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }

        let path = self.source_path(source_path)?;
        let content = std::fs::read_to_string(&path).map_err(NodeError::Io)?;
        let node_file: NodeFile = toml::from_str(&content)?;
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

/// Per-expanded-node provenance, consumed by the runtime to attach
/// [`crate::NodeInstanceSource`]. `source_node_id` is the id within the source
/// the node came from; `source_path` is that source's path (differs per level
/// for nested instances).
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedNodeMeta {
    pub expanded_id: Uuid,
    pub source_node_id: Uuid,
    pub source_path: String,
}

/// Result of expanding one instance node against its source.
#[derive(Debug, Clone, PartialEq)]
pub struct ExpandedSubtree {
    /// Expanded, merged, reparented nodes (root first), with `instance`/`overrides` cleared.
    pub nodes: Vec<NodeData>,
    /// Map from source-internal node UUID -> expanded UUID (root maps to the instance id).
    pub source_to_expanded: HashMap<Uuid, Uuid>,
    /// Provenance for every expanded node, in `nodes` order.
    pub meta: Vec<ExpandedNodeMeta>,
    /// Non-fatal issues (e.g. an `overrides.nodes.<uuid>` key matching no source node).
    pub warnings: Vec<String>,
}

/// Deterministic, collision-free expanded id for a source descendant. Pure in
/// `(instance_root, source_node)` so override keys (which reference the
/// source-internal id) stay resolvable across loads.
pub fn remap_descendant_id(instance_root: Uuid, source_node: Uuid) -> Uuid {
    let mut bytes = [0u8; 32];
    bytes[..16].copy_from_slice(instance_root.as_bytes());
    bytes[16..].copy_from_slice(source_node.as_bytes());
    Uuid::new_v5(&Uuid::NAMESPACE_OID, &bytes)
}

/// Typed view over an instance node's `overrides` delta table.
pub struct OverrideDelta<'a> {
    table: Option<&'a toml::Table>,
}

impl<'a> OverrideDelta<'a> {
    pub fn new(table: Option<&'a toml::Table>) -> Self {
        Self { table }
    }

    fn root_section(&self, section: &str) -> Option<&'a toml::Table> {
        self.table?.get(section)?.as_table()
    }

    fn node_table(&self, node_id: Uuid) -> Option<&'a toml::Table> {
        self.table?
            .get("nodes")?
            .as_table()?
            .get(&node_id.to_string())?
            .as_table()
    }

    fn node_section(&self, node_id: Uuid, section: &str) -> Option<&'a toml::Table> {
        self.node_table(node_id)?.get(section)?.as_table()
    }

    /// Component/script field deltas for a node (`is_root` selects the
    /// top-level section vs the `nodes.<uuid>` section).
    pub fn section_for(
        &self,
        is_root: bool,
        node_id: Uuid,
        section: &str,
    ) -> Option<&'a toml::Table> {
        if is_root {
            self.root_section(section)
        } else {
            self.node_section(node_id, section)
        }
    }

    pub fn value_for(&self, is_root: bool, node_id: Uuid, name: &str) -> Option<&'a toml::Value> {
        if is_root {
            self.table?.get(name)
        } else {
            self.node_table(node_id)?.get(name)
        }
    }

    /// Descendant transform_3d override (root placement is the node's own transform).
    pub fn transform_3d_for(&self, is_root: bool, node_id: Uuid) -> Option<&'a toml::Table> {
        if is_root {
            None
        } else {
            self.node_section(node_id, "transform_3d")
        }
    }

    pub fn transform_2d_for(&self, is_root: bool, node_id: Uuid) -> Option<&'a toml::Table> {
        if is_root {
            None
        } else {
            self.node_section(node_id, "transform_2d")
        }
    }

    fn structural(&self) -> Option<&'a toml::Table> {
        self.root_section("structural")
    }

    /// Friendly component names removed from the given node key
    /// (`SELF_KEY` for the root, else the source-internal UUID string).
    pub fn removed_components(&self, node_key: &str) -> Vec<String> {
        self.structural()
            .and_then(|s| s.get("removed_components"))
            .and_then(toml::Value::as_table)
            .and_then(|m| m.get(node_key))
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn removed_scripts(&self, node_key: &str) -> Vec<String> {
        self.structural()
            .and_then(|s| s.get("removed_scripts"))
            .and_then(toml::Value::as_table)
            .and_then(|m| m.get(node_key))
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Node asset-internal node UUIDs to drop from the expansion (descendants drop with them).
    pub fn removed_nodes(&self) -> Vec<Uuid> {
        self.structural()
            .and_then(|s| s.get("removed_nodes"))
            .and_then(toml::Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .filter_map(|s| s.parse::<Uuid>().ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Extra child nodes authored directly on the instance (full `NodeData` tables).
    pub fn added_nodes(&self) -> Vec<&'a toml::Value> {
        self.structural()
            .and_then(|s| s.get("added_nodes"))
            .and_then(toml::Value::as_array)
            .map(|arr| arr.iter().collect())
            .unwrap_or_default()
    }

    /// Reject any `dimension` key appearing in a property-override delta. A
    /// node's kind is defined solely by its source file and is never overridable
    /// (see the node-dimensionality spec). The key is checked on the root delta
    /// (keyed by `root_id`) and on every `nodes.<uuid>` section (keyed by that
    /// uuid). Added-node tables legitimately carry `dimension` and are validated
    /// separately as full nodes.
    fn reject_dimension_overrides(&self, root_id: Uuid) -> Result<(), NodeError> {
        let Some(table) = self.table else {
            return Ok(());
        };
        if table.contains_key("dimension") {
            return Err(NodeError::DimensionNotOverridable { node: root_id });
        }
        if let Some(nodes) = table.get("nodes").and_then(toml::Value::as_table) {
            for (key, value) in nodes {
                let is_dim_override = value
                    .as_table()
                    .is_some_and(|t| t.contains_key("dimension"));
                if is_dim_override {
                    let node = key.parse::<Uuid>().unwrap_or_else(|_| Uuid::nil());
                    return Err(NodeError::DimensionNotOverridable { node });
                }
            }
        }
        Ok(())
    }
}

/// Provenance for one top-level instance after expansion: which expanded
/// entity is the instance root and the per-member source mapping used to
/// attach [`crate::NodeInstanceSource`] at load time.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceRootMeta {
    pub instance_root_id: Uuid,
    pub source_path: String,
    pub members: Vec<ExpandedNodeMeta>,
    pub warnings: Vec<String>,
}

/// Replace every instance node in `node_file` with its expanded subtree,
/// returning the flattened file and per-instance provenance. Plain (non-instance)
/// nodes pass through unchanged.
pub fn expand_all_instances(
    node_file: NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    let mut out_nodes: Vec<NodeData> = Vec::with_capacity(node_file.nodes.len());
    let mut metas: Vec<InstanceRootMeta> = Vec::new();

    for node in &node_file.nodes {
        let Some(path) = node.instance.clone() else {
            out_nodes.push(node.clone());
            continue;
        };
        let source = resolver.resolve(&path)?;
        let mut guard = HashSet::new();
        let sub = expand_instance_versioned(
            node,
            &source,
            node_file.header.format_version,
            resolver,
            &mut guard,
        )?;
        metas.push(InstanceRootMeta {
            instance_root_id: node.id,
            source_path: path,
            members: sub.meta,
            warnings: sub.warnings,
        });
        out_nodes.extend(sub.nodes);
    }

    Ok((
        NodeFile {
            header: node_file.header,
            nodes: out_nodes,
        },
        metas,
    ))
}

/// Expand `instance_node` (which must carry `instance = Some(path)`) against its
/// resolved `source`. `cycle_guard` holds the chain of source paths currently
/// being expanded; the caller may pass an empty set.
pub fn expand_instance(
    instance_node: &NodeData,
    source: &NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
) -> Result<ExpandedSubtree, NodeError> {
    // No containing-file version in hand on this public entry point: fall back to
    // the source's own `format_version` for added-node dimension resolution. The
    // instance file and its node assets are co-versioned in practice, so this is the
    // soundest available proxy without a breaking signature change.
    let version = source.header.format_version;
    expand_instance_versioned(instance_node, source, version, resolver, cycle_guard)
}

fn expand_instance_versioned(
    instance_node: &NodeData,
    source: &NodeFile,
    file_version: u32,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
) -> Result<ExpandedSubtree, NodeError> {
    let source_path = instance_node.instance.clone().unwrap_or_default();
    let mut subtree = ExpandedSubtree {
        nodes: Vec::new(),
        source_to_expanded: HashMap::new(),
        meta: Vec::new(),
        warnings: Vec::new(),
    };
    // The instance root's 3D placement defaults to identity when the instance
    // node authored no `[node.transform_3d]` table (general/2D instance nodes, or
    // a 3D node left at identity). Deep override validation is a later task; this
    // preserves the prior identity-on-absent behavior.
    let root_transform_3d = instance_node.transform_3d.clone().unwrap_or_default();
    expand_internal(
        instance_node.id,
        &instance_node.name,
        instance_node.order,
        instance_node.parent,
        &root_transform_3d,
        instance_node.transform_2d.as_ref(),
        instance_node.overrides.as_ref(),
        &source_path,
        source,
        file_version,
        resolver,
        cycle_guard,
        &mut subtree,
    )?;
    Ok(subtree)
}

#[allow(clippy::too_many_arguments)]
fn expand_internal(
    root_id: Uuid,
    root_name: &str,
    root_order: i32,
    root_parent: Option<Uuid>,
    root_transform_3d: &Transform3DData,
    root_transform_2d: Option<&Transform2DData>,
    overrides: Option<&toml::Table>,
    source_path: &str,
    source: &NodeFile,
    file_version: u32,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
    out: &mut ExpandedSubtree,
) -> Result<(), NodeError> {
    if !cycle_guard.insert(source_path.to_string()) {
        return Err(NodeError::CyclicInstance(source_path.to_string()));
    }
    let result = expand_body(
        root_id,
        root_name,
        root_order,
        root_parent,
        root_transform_3d,
        root_transform_2d,
        overrides,
        source_path,
        source,
        file_version,
        resolver,
        cycle_guard,
        out,
    );
    cycle_guard.remove(source_path);
    result
}

#[allow(clippy::too_many_arguments)]
fn expand_body(
    root_id: Uuid,
    root_name: &str,
    root_order: i32,
    root_parent: Option<Uuid>,
    root_transform_3d: &Transform3DData,
    root_transform_2d: Option<&Transform2DData>,
    overrides: Option<&toml::Table>,
    source_path: &str,
    source: &NodeFile,
    file_version: u32,
    resolver: &mut dyn NodeInstanceResolver,
    cycle_guard: &mut HashSet<String>,
    out: &mut ExpandedSubtree,
) -> Result<(), NodeError> {
    let delta = OverrideDelta::new(overrides);

    // A node's kind is defined solely by its source file: reject any attempt to
    // override `dimension` through the delta before doing any work.
    delta.reject_dimension_overrides(root_id)?;

    // Resolve every source node's authoritative dimension so transform overrides
    // can be validated against the target node's kind (a transform override on a
    // general node, or a cross-dimension override, is a load error). This
    // also surfaces a malformed source (missing/disagreeing dimension key) at
    // expansion time. The returned map is keyed by the source-internal node id.
    let source_dims = crate::load::resolve_typed_node_dimensions(source)?;

    // A transform override must match the target node's kind: `transform_3d` only
    // on a 3D node, `transform_2d` only on a 2D node, and neither on a general
    // node. Cross-dimension or general-targeted transform overrides are load
    // errors so a misdirected placement is never silently dropped. Descendant
    // override keys reference the
    // source-internal node id; an orphan key (no matching source node) is left to
    // the existing orphan-warning path.
    for node in &source.nodes {
        let Some(&dim) = source_dims.get(&node.id) else {
            continue;
        };
        let has_3d = delta.transform_3d_for(false, node.id).is_some();
        let has_2d = delta.transform_2d_for(false, node.id).is_some();
        if has_3d && dim != NodeDimension::D3 {
            return Err(NodeError::InvalidTransformOverride {
                node: node.id,
                node_kind: dim.as_serialized_key().to_string(),
                detail: "transform_3d".to_string(),
            });
        }
        if has_2d && dim != NodeDimension::D2 {
            return Err(NodeError::InvalidTransformOverride {
                node: node.id,
                node_kind: dim.as_serialized_key().to_string(),
                detail: "transform_2d".to_string(),
            });
        }
    }

    // Identify the single source root.
    let roots: Vec<&NodeData> = source.nodes.iter().filter(|n| n.parent.is_none()).collect();
    if roots.len() != 1 {
        return Err(NodeError::InvalidRootCount(roots.len()));
    }
    let source_root_id = roots[0].id;

    // Removed-node closure (a removed node drops its descendants too).
    let removed = removed_node_closure(source, &delta.removed_nodes());

    // Precompute id mapping for every (non-removed) source node.
    let mut id_map: HashMap<Uuid, Uuid> = HashMap::new();
    for node in &source.nodes {
        if removed.contains(&node.id) {
            continue;
        }
        let expanded = if node.id == source_root_id {
            root_id
        } else {
            remap_descendant_id(root_id, node.id)
        };
        id_map.insert(node.id, expanded);
    }

    // Warn about overrides that target a node not present in the source.
    warn_orphan_node_overrides(&delta, source, source_path, out);

    for node in topological_sort(&source.nodes) {
        if removed.contains(&node.id) {
            continue;
        }
        let is_root = node.id == source_root_id;
        let expanded_id = id_map[&node.id];
        let expanded_parent = if is_root {
            root_parent
        } else {
            node.parent.and_then(|p| id_map.get(&p).copied())
        };
        let node_key = if is_root {
            SELF_KEY.to_string()
        } else {
            node.id.to_string()
        };

        if node.instance.is_some() {
            // Nested source: recurse, then overlay the OUTER delta onto its root.
            let nested_path = node.instance.clone().unwrap_or_default();
            let nested_source = resolver.resolve(&nested_path)?;
            let placement_3d = if is_root {
                root_transform_3d.clone()
            } else {
                let mut t = node.transform_3d.clone().unwrap_or_default();
                if let Some(d) = delta.transform_3d_for(false, node.id) {
                    apply_transform_3d_delta(&mut t, d);
                }
                t
            };
            let placement_2d = if is_root {
                root_transform_2d.cloned()
            } else {
                node.transform_2d.clone()
            };
            let before_len = out.nodes.len();
            let nested_version = nested_source.header.format_version;
            expand_internal(
                expanded_id,
                &node.name,
                node.order,
                expanded_parent,
                &placement_3d,
                placement_2d.as_ref(),
                node.overrides.as_ref(),
                &nested_path,
                &nested_source,
                nested_version,
                resolver,
                cycle_guard,
                out,
            )?;
            // Overlay outer component/script deltas that target this nested root.
            if let Some(root_node) = out.nodes.get_mut(before_len) {
                if let Some(c) = delta.section_for(is_root, node.id, "components") {
                    deep_merge(&mut root_node.components, c);
                }
                if let Some(s) = delta.section_for(is_root, node.id, "scripts") {
                    merge_scripts_section(&mut root_node.scripts, s);
                }
                if let Some(refs) = delta.value_for(is_root, node.id, "refs") {
                    root_node.refs = refs.clone().try_into()?;
                }
                for removed_comp in delta.removed_components(&node_key) {
                    root_node.components.remove(&removed_comp);
                }
                for removed_script in delta.removed_scripts(&node_key) {
                    root_node.scripts.remove(&removed_script);
                }
            }
            out.source_to_expanded.insert(node.id, expanded_id);
            continue;
        }

        // Ordinary node: clone + merge deltas.
        let mut expanded = node.clone();
        expanded.id = expanded_id;
        expanded.parent = expanded_parent;
        expanded.instance = None;
        expanded.overrides = None;

        if is_root {
            expanded.name = root_name.to_string();
            expanded.order = root_order;
            // Keep the root's transform key matching its own dimension: a 3D root
            // takes the 3D placement, a 2D root takes the 2D placement, a general
            // root carries neither. (`root_transform_3d` is identity when the root
            // authored no 3D table, so we must not force a 3D table onto a
            // non-3D root.)
            expanded.transform_3d = node
                .transform_3d
                .as_ref()
                .map(|_| root_transform_3d.clone());
            expanded.transform_2d = root_transform_2d.cloned();
        } else {
            if let Some(d) = delta.transform_3d_for(false, node.id) {
                let mut t = expanded.transform_3d.clone().unwrap_or_default();
                apply_transform_3d_delta(&mut t, d);
                expanded.transform_3d = Some(t);
            }
            if let (Some(t2), Some(d)) = (
                expanded.transform_2d.as_mut(),
                delta.transform_2d_for(false, node.id),
            ) {
                apply_transform_2d_delta(t2, d);
            }
        }

        if let Some(c) = delta.section_for(is_root, node.id, "components") {
            deep_merge(&mut expanded.components, c);
        }
        if let Some(s) = delta.section_for(is_root, node.id, "scripts") {
            merge_scripts_section(&mut expanded.scripts, s);
        }
        if let Some(refs) = delta.value_for(is_root, node.id, "refs") {
            expanded.refs = refs.clone().try_into()?;
        }
        for removed_comp in delta.removed_components(&node_key) {
            expanded.components.remove(&removed_comp);
        }
        for removed_script in delta.removed_scripts(&node_key) {
            expanded.scripts.remove(&removed_script);
        }

        out.source_to_expanded.insert(node.id, expanded_id);
        out.meta.push(ExpandedNodeMeta {
            expanded_id,
            source_node_id: node.id,
            source_path: source_path.to_string(),
        });
        out.nodes.push(expanded);
    }

    // Structural added child nodes (authored directly on the instance). An
    // added node embeds a full node table, so it is validated like any node: its
    // own declared dimension and the strict direct-edge rule against its
    // attachment point. The default
    // attachment is the instance root, whose kind is the source root's resolved
    // dimension; a dimensional added node under a general root, or a different
    // dimension than a dimensional root, is rejected. An added node that names
    // its own parent attaches there; that edge is covered by the whole-file
    // `validate_dimensional_hierarchy` pass after expansion.
    let root_dim = source_dims.get(&source_root_id).copied();
    for value in delta.added_nodes() {
        match value.clone().try_into::<NodeData>() {
            Ok(mut added) => {
                let added_dim = resolve_added_node_dimension(&added, file_version)?;
                let attaches_to_root = added.parent.is_none();
                if attaches_to_root {
                    if let Some(parent_dim) = root_dim {
                        crate::load::validate_dimension_edge(
                            added.id, added_dim, root_id, parent_dim,
                        )?;
                    }
                    added.parent = Some(root_id);
                }
                added.instance = None;
                added.overrides = None;
                out.nodes.push(added);
            }
            Err(err) => out.warnings.push(format!(
                "instance '{source_path}' has an invalid added_node: {err}"
            )),
        }
    }

    Ok(())
}

/// Set of source node ids removed by the delta, plus all of their descendants.
fn removed_node_closure(source: &NodeFile, seeds: &[Uuid]) -> HashSet<Uuid> {
    let mut children: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for node in &source.nodes {
        if let Some(parent) = node.parent {
            children.entry(parent).or_default().push(node.id);
        }
    }
    let mut removed = HashSet::new();
    let mut queue: VecDeque<Uuid> = seeds.iter().copied().collect();
    while let Some(id) = queue.pop_front() {
        if !removed.insert(id) {
            continue;
        }
        if let Some(kids) = children.get(&id) {
            queue.extend(kids.iter().copied());
        }
    }
    removed
}

fn warn_orphan_node_overrides(
    delta: &OverrideDelta,
    source: &NodeFile,
    source_path: &str,
    out: &mut ExpandedSubtree,
) {
    let Some(nodes) = delta
        .table
        .and_then(|t| t.get("nodes"))
        .and_then(toml::Value::as_table)
    else {
        return;
    };
    let known: HashSet<Uuid> = source.nodes.iter().map(|n| n.id).collect();
    for key in nodes.keys() {
        match key.parse::<Uuid>() {
            Ok(id) if known.contains(&id) => {}
            _ => out.warnings.push(format!(
                "instance '{source_path}' overrides node '{key}' which is not in the source"
            )),
        }
    }
}

/// Recursive table overlay: scalar/array overlay replaces; tables merge.
fn deep_merge(base: &mut toml::Table, overlay: &toml::Table) {
    for (key, value) in overlay {
        match (base.get_mut(key), value) {
            (Some(toml::Value::Table(base_child)), toml::Value::Table(overlay_child)) => {
                deep_merge(base_child, overlay_child);
            }
            _ => {
                base.insert(key.clone(), value.clone());
            }
        }
    }
}

/// Overlay an instance override's `scripts` section onto a prototype node's
/// `scripts` table, routing each entry by its authored name's language.
///
/// - **Managed (C#)** entries keep the existing recursive [`deep_merge`]
///   behavior byte-for-byte: field-map canonicalization already flattened their
///   field keys, so the schema-driven overlay stays authoritative.
/// - **Native (Rust)** entries take a schema-less, top-level key-wise overlay:
///   the instance's value for each top-level field key replaces the prototype's,
///   and field keys present only in the prototype survive. Native fields are
///   typed at attach time from the plugin's own blob, so no C# field map is
///   needed here. There are no historical/alias names for native scripts in v1,
///   so the script name is matched exactly.
///
/// For a scripts section that contains only managed entries this is identical to
/// `deep_merge`.
fn merge_scripts_section(base: &mut toml::Table, overlay: &toml::Table) {
    for (name, overlay_value) in overlay {
        match (
            is_native_script_name(name),
            base.get_mut(name),
            overlay_value,
        ) {
            // Native script present on both sides: shallow, top-level key-wise merge.
            (true, Some(toml::Value::Table(base_fields)), toml::Value::Table(overlay_fields)) => {
                for (key, value) in overlay_fields {
                    base_fields.insert(key.clone(), value.clone());
                }
            }
            // Managed script present on both sides: recursive overlay (unchanged).
            (false, Some(toml::Value::Table(base_child)), toml::Value::Table(overlay_child)) => {
                deep_merge(base_child, overlay_child);
            }
            // New entry, or a non-table on either side: replace wholesale.
            _ => {
                base.insert(name.clone(), overlay_value.clone());
            }
        }
    }
}

fn apply_transform_3d_delta(base: &mut Transform3DData, delta: &toml::Table) {
    if let Some(p) = delta.get("position").and_then(toml_f32_array::<3>) {
        base.position = p;
    }
    if let Some(r) = delta.get("rotation").and_then(toml_f32_array::<4>) {
        base.rotation = r;
    }
    if let Some(s) = delta.get("scale").and_then(toml_f32_array::<3>) {
        base.scale = s;
    }
}

fn apply_transform_2d_delta(base: &mut Transform2DData, delta: &toml::Table) {
    if let Some(p) = delta.get("position").and_then(toml_f32_array::<2>) {
        base.position = p;
    }
    if let Some(r) = delta.get("rotation").and_then(toml::Value::as_float) {
        base.rotation = r as f32;
    }
    if let Some(s) = delta.get("scale").and_then(toml_f32_array::<2>) {
        base.scale = s;
    }
}

fn toml_f32_array<const N: usize>(value: &toml::Value) -> Option<[f32; N]> {
    let arr = value.as_array()?;
    if arr.len() != N {
        return None;
    }
    let mut out = [0.0f32; N];
    for (slot, item) in out.iter_mut().zip(arr) {
        *slot = match item {
            toml::Value::Float(f) => *f as f32,
            toml::Value::Integer(i) => *i as f32,
            _ => return None,
        };
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "scripting")]
    use acacia_scripting_core::field_map::{FieldBlobEntry, FieldEntry, FieldMapResource};

    fn header() -> crate::file::NodeHeader {
        crate::file::NodeHeader {
            id: Uuid::from_u128(0xAB),
            name: "source".to_string(),
            format_version: 1,
            settings: Default::default(),
        }
    }

    fn node(id: u128, name: &str, parent: Option<u128>) -> NodeData {
        NodeData {
            id: Uuid::from_u128(id),
            name: name.to_string(),
            order: 0,
            parent: parent.map(Uuid::from_u128),
            dimension: Some("3d".to_string()),
            transform_3d: Some(Transform3DData::default()),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            refs: crate::file::SerializedReferenceTable::new(),
            instance: None,
            overrides: None,
        }
    }

    fn with_component(mut n: NodeData, comp: &str, fields: toml::Table) -> NodeData {
        n.components
            .insert(comp.to_string(), toml::Value::Table(fields));
        n
    }

    fn table(pairs: &[(&str, toml::Value)]) -> toml::Table {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    struct MapResolver(HashMap<String, NodeFile>);
    impl NodeInstanceResolver for MapResolver {
        fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
            self.0
                .get(source_path)
                .cloned()
                .ok_or_else(|| NodeError::UnknownComponent(source_path.to_string()))
        }
    }

    fn no_resolver() -> MapResolver {
        MapResolver(HashMap::new())
    }

    #[cfg(feature = "scripting")]
    fn alias_field_map() -> FieldMapResource {
        let mut map = FieldMapResource::from_entries(vec![
            acacia_scripting_core::field_map::seal_script_layout_fingerprint(FieldBlobEntry {
                network_schema_id: 0,
                type_id: 1,
                layout_fingerprint: 0,
                type_aliases: vec![],
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: 1,
                    ecs_offset: 0,
                    name: "New.Value".into(),
                    aliases: vec!["Old.Value".into()],
                }],
                dynamic_fields: vec![],
                default_blob: vec![0; 4],
                dynamic_defaults: vec![],
            })
            .unwrap(),
        ]);
        map.register_name("Game.Script".into(), 1);
        map
    }

    #[cfg(feature = "scripting")]
    fn aliased_script(value: i64) -> toml::Value {
        toml::Value::Table(toml::Table::from_iter([(
            "Old.Value".into(),
            toml::Value::Integer(value),
        )]))
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn canonicalizes_node_override_and_added_node_layers_independently() {
        let field_map = alias_field_map();
        let mut root = node(1, "root", None);
        root.scripts.insert("Game.Script".into(), aliased_script(1));

        let mut root_scripts = toml::Table::new();
        root_scripts.insert("Game.Script".into(), aliased_script(2));
        let mut descendant_scripts = toml::Table::new();
        descendant_scripts.insert("Game.Script".into(), aliased_script(3));
        let mut descendant_override = toml::Table::new();
        descendant_override.insert("scripts".into(), toml::Value::Table(descendant_scripts));
        let mut node_overrides = toml::Table::new();
        node_overrides.insert(
            Uuid::from_u128(2).to_string(),
            toml::Value::Table(descendant_override),
        );

        let mut added = node(3, "added", None);
        added
            .scripts
            .insert("Game.Script".into(), aliased_script(4));
        let added = toml::Value::try_from(added).unwrap();
        let mut structural = toml::Table::new();
        structural.insert("added_nodes".into(), toml::Value::Array(vec![added]));

        root.overrides = Some(toml::Table::from_iter([
            ("scripts".into(), toml::Value::Table(root_scripts)),
            ("nodes".into(), toml::Value::Table(node_overrides)),
            ("structural".into(), toml::Value::Table(structural)),
        ]));
        canonicalize_node_data_script_aliases(&mut root, &field_map).unwrap();
        let root = &root;
        assert_eq!(
            root.scripts["Game.Script"].as_table().unwrap()["New.Value"].as_integer(),
            Some(1)
        );
        let overrides = root.overrides.as_ref().unwrap();
        assert_eq!(
            overrides["scripts"]["Game.Script"]["New.Value"].as_integer(),
            Some(2)
        );
        assert_eq!(
            overrides["nodes"][&Uuid::from_u128(2).to_string()]["scripts"]["Game.Script"]
                ["New.Value"]
                .as_integer(),
            Some(3)
        );
        assert_eq!(
            overrides["structural"]["added_nodes"].as_array().unwrap()[0]["scripts"]["Game.Script"]
                ["New.Value"]
                .as_integer(),
            Some(4)
        );
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn canonicalizing_field_aliases_preserves_disabled_script_metadata() {
        let field_map = alias_field_map();
        let mut root = node(1, "root", None);
        let mut script = aliased_script(7).as_table().unwrap().clone();
        crate::file::set_script_table_enabled(&mut script, false);
        root.scripts
            .insert("Game.Script".into(), toml::Value::Table(script));
        let mut file = NodeFile {
            header: header(),
            nodes: vec![root],
        };

        canonicalize_node_file_script_aliases(&mut file, &field_map).unwrap();

        let script = file.nodes[0].scripts["Game.Script"].as_table().unwrap();
        assert_eq!(script["New.Value"].as_integer(), Some(7));
        assert!(!script.contains_key("Old.Value"));
        assert!(!crate::file::script_table_enabled(script));
        assert_eq!(
            script[crate::file::SCRIPT_METADATA_TABLE][crate::file::SCRIPT_ENABLED_FIELD].as_bool(),
            Some(false)
        );
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn alias_aware_expansion_normalizes_source_and_override_before_merge() {
        let field_map = alias_field_map();
        let mut source_root = node(10, "source", None);
        source_root
            .scripts
            .insert("Game.Script".into(), aliased_script(1));
        source_root.scripts.insert(
            "Unknown.Script".into(),
            toml::Value::Table(toml::toml! { Keep = "verbatim" }),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };

        let mut instance = instance_of("source.acacia", 20);
        let mut override_fields = toml::Table::new();
        override_fields.insert("New.Value".into(), toml::Value::Integer(9));
        let mut script_overrides = toml::Table::new();
        script_overrides.insert("Game.Script".into(), toml::Value::Table(override_fields));
        instance.overrides = Some(toml::Table::from_iter([(
            "scripts".into(),
            toml::Value::Table(script_overrides),
        )]));
        let world = NodeFile {
            header: header(),
            nodes: vec![instance],
        };
        let mut resolver = MapResolver(HashMap::from([("source.acacia".into(), source)]));

        let (expanded, _) =
            expand_all_instances_with_field_map(world, &mut resolver, &field_map).unwrap();
        let script = expanded.nodes[0].scripts["Game.Script"].as_table().unwrap();
        assert_eq!(script["New.Value"].as_integer(), Some(9));
        assert!(!script.contains_key("Old.Value"));
        assert_eq!(
            expanded.nodes[0].scripts["Unknown.Script"]["Keep"].as_str(),
            Some("verbatim")
        );
    }

    fn instance_of(path: &str, id: u128) -> NodeData {
        let mut n = node(id, "instance", None);
        n.instance = Some(path.to_string());
        n
    }

    /// Build an instance override whose root `scripts` section carries one
    /// entry `name` with the given field table.
    fn script_override(name: &str, fields: toml::Table) -> toml::Table {
        toml::Table::from_iter([(
            "scripts".into(),
            toml::Value::Table(toml::Table::from_iter([(
                name.into(),
                toml::Value::Table(fields),
            )])),
        )])
    }

    #[test]
    fn is_native_script_name_partitions_by_separator() {
        // Native (Rust) `<crate>::<Type>` names always carry `::`.
        assert!(is_native_script_name("my_game::Player"));
        assert!(is_native_script_name("a::B"));
        // Managed (C#) `Namespace.Type` names never do.
        assert!(!is_native_script_name("Game.Player"));
        assert!(!is_native_script_name("Player"));
        assert!(!is_native_script_name("A.B.C.D"));
    }

    #[test]
    fn native_script_override_replaces_top_level_keys_shallowly() {
        // Prototype native script with a scalar and a nested-table field.
        let mut source_root = node(0x10, "Root", None);
        source_root.scripts.insert(
            "game::Enemy".into(),
            toml::Value::Table(table(&[
                ("speed", 5.into()),
                ("health", 100.into()),
                (
                    "config",
                    toml::Value::Table(table(&[("x", 0.into()), ("y", 0.into())])),
                ),
            ])),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };

        // Instance overrides `speed` and `config`; leaves `health` untouched.
        let mut inst = instance_of("p", 0xF0);
        inst.overrides = Some(script_override(
            "game::Enemy",
            table(&[
                ("speed", 9.into()),
                ("config", toml::Value::Table(table(&[("x", 1.into())]))),
            ]),
        ));

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let script = result.nodes[0].scripts["game::Enemy"].as_table().unwrap();
        assert_eq!(script["speed"].as_integer(), Some(9));
        // Prototype-only top-level key survives.
        assert_eq!(script["health"].as_integer(), Some(100));
        // Nested table is replaced wholesale (shallow), NOT deep-merged: the
        // prototype's `y` is gone because the instance's `config` value wins.
        let config = script["config"].as_table().unwrap();
        assert_eq!(config["x"].as_integer(), Some(1));
        assert!(
            !config.contains_key("y"),
            "native override must replace the nested table wholesale, got {config:?}"
        );
    }

    #[test]
    fn native_script_instance_without_override_preserves_prototype() {
        let mut source_root = node(0x10, "Root", None);
        source_root.scripts.insert(
            "game::Enemy".into(),
            toml::Value::Table(table(&[("speed", 5.into())])),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };
        let inst = instance_of("p", 0xF0);

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let script = result.nodes[0].scripts["game::Enemy"].as_table().unwrap();
        assert_eq!(script["speed"].as_integer(), Some(5));
    }

    #[test]
    fn mixed_language_node_routes_each_entry_by_language() {
        // A single prototype node carrying BOTH a managed and a native script,
        // each with a nested-table field.
        let mut source_root = node(0x10, "Root", None);
        source_root.scripts.insert(
            "Game.Managed".into(),
            toml::Value::Table(table(&[(
                "cfg",
                toml::Value::Table(table(&[("a", 1.into()), ("b", 2.into())])),
            )])),
        );
        source_root.scripts.insert(
            "game::Native".into(),
            toml::Value::Table(table(&[(
                "cfg",
                toml::Value::Table(table(&[("a", 1.into()), ("b", 2.into())])),
            )])),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };

        // Override the nested `cfg.a` on both, via the raw (no-field-map) path.
        let mut scripts = toml::Table::new();
        scripts.insert(
            "Game.Managed".into(),
            toml::Value::Table(table(&[(
                "cfg",
                toml::Value::Table(table(&[("a", 9.into())])),
            )])),
        );
        scripts.insert(
            "game::Native".into(),
            toml::Value::Table(table(&[(
                "cfg",
                toml::Value::Table(table(&[("a", 9.into())])),
            )])),
        );
        let mut inst = instance_of("p", 0xF0);
        inst.overrides = Some(toml::Table::from_iter([(
            "scripts".into(),
            toml::Value::Table(scripts),
        )]));

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let scripts = &result.nodes[0].scripts;
        // Managed entry: nested table DEEP-merged (b survives).
        let managed_cfg = scripts["Game.Managed"]["cfg"].as_table().unwrap();
        assert_eq!(managed_cfg["a"].as_integer(), Some(9));
        assert_eq!(managed_cfg["b"].as_integer(), Some(2));
        // Native entry: nested table SHALLOW-replaced (b is gone).
        let native_cfg = scripts["game::Native"]["cfg"].as_table().unwrap();
        assert_eq!(native_cfg["a"].as_integer(), Some(9));
        assert!(!native_cfg.contains_key("b"));
    }

    #[test]
    fn expand_all_instances_merges_native_scripts_without_field_map() {
        let mut source_root = node(0x10, "Root", None);
        source_root.scripts.insert(
            "game::Enemy".into(),
            toml::Value::Table(table(&[("speed", 5.into()), ("health", 100.into())])),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };
        let mut inst = instance_of("proto.acacia", 0xF0);
        inst.overrides = Some(script_override(
            "game::Enemy",
            table(&[("speed", 9.into())]),
        ));
        let world = NodeFile {
            header: header(),
            nodes: vec![inst],
        };
        let mut resolver = MapResolver(HashMap::from([("proto.acacia".into(), source)]));

        let (expanded, _) = expand_all_instances(world, &mut resolver).unwrap();
        let script = expanded.nodes[0].scripts["game::Enemy"].as_table().unwrap();
        assert_eq!(script["speed"].as_integer(), Some(9));
        assert_eq!(script["health"].as_integer(), Some(100));
    }

    #[cfg(feature = "scripting")]
    #[test]
    fn field_map_path_passes_native_scripts_through_verbatim_and_shallow() {
        // The C# field map does not know native (`::`) scripts; they must survive
        // canonicalization verbatim and take the shallow native merge, while a
        // managed script on the same node still canonicalizes + deep-merges.
        let field_map = alias_field_map();
        let mut source_root = node(0x10, "Root", None);
        source_root
            .scripts
            .insert("Game.Script".into(), aliased_script(1));
        source_root.scripts.insert(
            "game::Native".into(),
            toml::Value::Table(table(&[
                ("speed", 5.into()),
                (
                    "cfg",
                    toml::Value::Table(table(&[("a", 1.into()), ("b", 2.into())])),
                ),
            ])),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };

        let mut instance = instance_of("source.acacia", 0xF0);
        let mut scripts = toml::Table::new();
        // Managed override authored with the historical field alias.
        scripts.insert(
            "Game.Script".into(),
            toml::Value::Table(table(&[("Old.Value", 9.into())])),
        );
        // Native override touches only `cfg.a`.
        scripts.insert(
            "game::Native".into(),
            toml::Value::Table(table(&[(
                "cfg",
                toml::Value::Table(table(&[("a", 9.into())])),
            )])),
        );
        instance.overrides = Some(toml::Table::from_iter([(
            "scripts".into(),
            toml::Value::Table(scripts),
        )]));
        let world = NodeFile {
            header: header(),
            nodes: vec![instance],
        };
        let mut resolver = MapResolver(HashMap::from([("source.acacia".into(), source)]));

        let (expanded, _) =
            expand_all_instances_with_field_map(world, &mut resolver, &field_map).unwrap();
        let scripts = &expanded.nodes[0].scripts;
        // Managed: canonicalized to `New.Value` and deep-merged.
        let managed = scripts["Game.Script"].as_table().unwrap();
        assert_eq!(managed["New.Value"].as_integer(), Some(9));
        assert!(!managed.contains_key("Old.Value"));
        // Native: verbatim name, scalar overridden, nested `cfg` replaced shallowly.
        let native = scripts["game::Native"].as_table().unwrap();
        assert_eq!(native["speed"].as_integer(), Some(5));
        let cfg = native["cfg"].as_table().unwrap();
        assert_eq!(cfg["a"].as_integer(), Some(9));
        assert!(!cfg.contains_key("b"));
    }

    #[test]
    fn merged_native_script_round_trips_through_binary() {
        let mut source_root = node(0x10, "Root", None);
        source_root.scripts.insert(
            "game::Enemy".into(),
            toml::Value::Table(table(&[("speed", 5.into()), ("health", 100.into())])),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![source_root],
        };
        let mut inst = instance_of("p", 0xF0);
        inst.overrides = Some(script_override(
            "game::Enemy",
            table(&[("speed", 9.into())]),
        ));

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let expanded = NodeFile {
            header: header(),
            nodes: result.nodes,
        };

        let bytes = crate::binary::write_binary(&expanded).unwrap();
        let restored = crate::binary::read_binary(&bytes).unwrap();
        let script = restored.nodes[0].scripts["game::Enemy"].as_table().unwrap();
        assert_eq!(script["speed"].as_integer(), Some(9));
        assert_eq!(script["health"].as_integer(), Some(100));
    }

    #[test]
    fn remap_is_deterministic_and_collision_free() {
        let root = Uuid::from_u128(1);
        let a = Uuid::from_u128(2);
        let b = Uuid::from_u128(3);
        assert_eq!(remap_descendant_id(root, a), remap_descendant_id(root, a));
        assert_ne!(remap_descendant_id(root, a), remap_descendant_id(root, b));
        assert_ne!(remap_descendant_id(root, a), a);
        // different instance roots produce different expanded ids for the same source node
        assert_ne!(
            remap_descendant_id(root, a),
            remap_descendant_id(Uuid::from_u128(9), a)
        );
    }

    #[test]
    fn expand_root_component_override() {
        let source = NodeFile {
            header: header(),
            nodes: vec![with_component(
                node(0x10, "Root", None),
                "Health",
                table(&[("max_hp", 100.into())]),
            )],
        };
        let inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "components".into(),
            toml::Value::Table(table(&[(
                "Health",
                toml::Value::Table(table(&[("max_hp", 50.into())])),
            )])),
        );
        let mut inst = inst;
        inst.overrides = Some(overrides);

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.nodes.len(), 1);
        let health = result.nodes[0].components["Health"].as_table().unwrap();
        assert_eq!(health["max_hp"].as_integer(), Some(50));
        // root keeps the instance's id and parent
        assert_eq!(result.nodes[0].id, inst.id);
    }

    #[test]
    fn expand_root_uses_instance_name_and_order() {
        let source = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "SourceRoot", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        inst.name = "authored_instance".to_string();
        inst.order = 42;

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();

        assert_eq!(result.nodes[0].id, inst.id);
        assert_eq!(result.nodes[0].name, "authored_instance");
        assert_eq!(result.nodes[0].order, 42);
    }

    #[test]
    fn expand_project_node_instances_uses_project_relative_paths() {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let project_root =
            std::env::temp_dir().join(format!("acacia-node-project-instances-{stamp}"));
        std::fs::create_dir_all(project_root.join("assets/node-assets")).unwrap();
        std::fs::write(
            project_root.join("assets/node-assets/enemy.acacia"),
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000101"
name = "enemy"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000110"
name = "Enemy"
order = 0
dimension = "2d"

[node.components.Health]
max_hp = 100

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#,
        )
        .unwrap();
        let world: NodeFile = toml::from_str(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "world"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "PlacedEnemy"
order = 7
dimension = "2d"
instance = "assets/node-assets/enemy.acacia"

[node.overrides.components.Health]
max_hp = 25

[node.transform_2d]
position = [3.0, 4.0]
rotation = 0.0
scale = [1.0, 1.0]
"#,
        )
        .unwrap();

        let (expanded, metas) = expand_project_node_instances(world, &project_root).unwrap();

        assert_eq!(expanded.nodes.len(), 1);
        assert_eq!(expanded.nodes[0].name, "PlacedEnemy");
        assert_eq!(expanded.nodes[0].order, 7);
        assert!(expanded.nodes[0].instance.is_none());
        assert!(expanded.nodes[0].overrides.is_none());
        assert_eq!(
            expanded.nodes[0]
                .components
                .get("Health")
                .and_then(toml::Value::as_table)
                .and_then(|table| table.get("max_hp"))
                .and_then(toml::Value::as_integer),
            Some(25)
        );
        assert_eq!(metas.len(), 1);
        assert_eq!(metas[0].source_path, "assets/node-assets/enemy.acacia");

        let _ = std::fs::remove_dir_all(project_root);
    }

    #[test]
    fn expand_project_node_instances_rejects_parent_dirs() {
        let world: NodeFile = toml::from_str(
            r#"[node_file]
id = "00000000-0000-0000-0000-000000000001"
name = "world"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-000000000030"
name = "EscapesProject"
order = 0
dimension = "2d"
instance = "../enemy.acacia"

[node.transform_2d]
position = [0.0, 0.0]
rotation = 0.0
scale = [1.0, 1.0]
"#,
        )
        .unwrap();

        let err = expand_project_node_instances(world, std::path::Path::new("/tmp")).unwrap_err();

        assert!(matches!(err, NodeError::Io(_)));
        assert!(err.to_string().contains("must be project-relative"));
    }

    #[test]
    fn expand_nested_descendant_override() {
        let source = NodeFile {
            header: header(),
            nodes: vec![
                node(0x10, "Root", None),
                with_component(
                    node(0x11, "Child", Some(0x10)),
                    "Health",
                    table(&[("max_hp", 100.into())]),
                ),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        let child_key = Uuid::from_u128(0x11).to_string();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[(
                    "components",
                    toml::Value::Table(table(&[(
                        "Health",
                        toml::Value::Table(table(&[("max_hp", 25.into())])),
                    )])),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);

        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.nodes.len(), 2);
        let child = result
            .nodes
            .iter()
            .find(|n| n.name == "Child")
            .expect("child present");
        assert_eq!(
            child.components["Health"].as_table().unwrap()["max_hp"].as_integer(),
            Some(25)
        );
        // child reparented under the instance root and remapped
        assert_eq!(child.parent, Some(inst.id));
        assert_eq!(
            child.id,
            remap_descendant_id(inst.id, Uuid::from_u128(0x11))
        );
    }

    #[test]
    fn expand_root_transform_uses_instance_placement() {
        let source = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "Root", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        inst.transform_3d.as_mut().unwrap().position = [5.0, 6.0, 7.0];
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(
            result.nodes[0].transform_3d.as_ref().unwrap().position,
            [5.0, 6.0, 7.0]
        );
    }

    #[test]
    fn expand_structural_remove_component() {
        let source = NodeFile {
            header: header(),
            nodes: vec![with_component(
                node(0x10, "Root", None),
                "Speed",
                table(&[("value", 3.into())]),
            )],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "removed_components",
                toml::Value::Table(table(&[(
                    SELF_KEY,
                    toml::Value::Array(vec!["Speed".into()]),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert!(!result.nodes[0].components.contains_key("Speed"));
    }

    #[test]
    fn expand_structural_remove_script() {
        let mut root = node(0x10, "Root", None);
        root.scripts.insert(
            "Game.OwnerScript".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        let source = NodeFile {
            header: header(),
            nodes: vec![root],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "removed_scripts",
                toml::Value::Table(table(&[(
                    SELF_KEY,
                    toml::Value::Array(vec!["Game.OwnerScript".into()]),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert!(!result.nodes[0].scripts.contains_key("Game.OwnerScript"));
    }

    #[test]
    fn expand_structural_removed_node_drops_descendants() {
        let source = NodeFile {
            header: header(),
            nodes: vec![
                node(0x10, "Root", None),
                node(0x11, "Branch", Some(0x10)),
                node(0x12, "Leaf", Some(0x11)),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "removed_nodes",
                toml::Value::Array(vec![Uuid::from_u128(0x11).to_string().into()]),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.nodes.len(), 1);
        assert_eq!(result.nodes[0].name, inst.name);
    }

    #[test]
    fn expand_nested_source() {
        let inner = NodeFile {
            header: header(),
            nodes: vec![with_component(
                node(0x20, "InnerRoot", None),
                "Health",
                table(&[("max_hp", 7.into())]),
            )],
        };
        let outer = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "OuterRoot", None), {
                let mut nested = node(0x11, "Nested", Some(0x10));
                nested.instance = Some("inner".to_string());
                nested
            }],
        };
        let mut resolver = MapResolver(HashMap::from([("inner".to_string(), inner)]));
        let inst = instance_of("outer", 0xF0);
        let mut all = HashMap::from([("outer".to_string(), outer.clone())]);
        let _ = all.remove("outer");
        let result = expand_instance(&inst, &outer, &mut resolver, &mut HashSet::new()).unwrap();
        // OuterRoot + InnerRoot
        assert_eq!(result.nodes.len(), 2);
        let inner_root = result.nodes.iter().find(|n| n.name == "Nested").unwrap();
        assert_eq!(
            inner_root.components["Health"].as_table().unwrap()["max_hp"].as_integer(),
            Some(7)
        );
        // nested root id = remap(outer_instance, nested_node) and reparented under outer root
        let nested_expanded = remap_descendant_id(inst.id, Uuid::from_u128(0x11));
        assert_eq!(inner_root.id, nested_expanded);
        assert_eq!(inner_root.parent, Some(inst.id));
    }

    #[test]
    fn expand_cycle_detected() {
        // a -> b -> a
        let a = NodeFile {
            header: header(),
            nodes: vec![{
                let mut n = node(0x10, "A", None);
                n.instance = Some("b".to_string());
                n
            }],
        };
        let b = NodeFile {
            header: header(),
            nodes: vec![{
                let mut n = node(0x20, "B", None);
                n.instance = Some("a".to_string());
                n
            }],
        };
        let mut resolver = MapResolver(HashMap::from([
            ("a".to_string(), a.clone()),
            ("b".to_string(), b),
        ]));
        let inst = instance_of("a", 0xF0);
        let err = expand_instance(&inst, &a, &mut resolver, &mut HashSet::new()).unwrap_err();
        assert!(matches!(err, NodeError::CyclicInstance(_)));
    }

    #[test]
    fn expand_warns_on_orphan_node_override() {
        let source = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "Root", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                Uuid::from_u128(0xDEAD).to_string().as_str(),
                toml::Value::Table(toml::Table::new()),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        assert_eq!(result.warnings.len(), 1);
        assert!(result.warnings[0].contains("not in the source"));
    }

    #[test]
    fn expand_added_node_appended_under_root() {
        let source = NodeFile {
            header: header(),
            nodes: vec![node(0x10, "Root", None)],
        };
        let mut inst = instance_of("p", 0xF0);
        let added = node(0x30, "Extra", None);
        let added_value = toml::Value::try_from(&added).unwrap();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[(
                "added_nodes",
                toml::Value::Array(vec![added_value]),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let extra = result.nodes.iter().find(|n| n.name == "Extra").unwrap();
        assert_eq!(extra.parent, Some(inst.id));
    }

    // ---- Instance-override dimension validation ----

    /// A strict [`NodeHeader`] so that source dimension resolution requires the
    /// `dimension` key and validates transform agreement.
    fn strict_header() -> crate::file::NodeHeader {
        crate::file::NodeHeader {
            id: Uuid::from_u128(0xAB),
            name: "source".to_string(),
            format_version: 1,
            settings: Default::default(),
        }
    }

    /// A node carrying an explicit `dimension` and the matching (or no)
    /// transform table.
    fn node_dim(id: u128, name: &str, parent: Option<u128>, dim: &str) -> NodeData {
        let mut n = node(id, name, parent);
        n.dimension = Some(dim.to_string());
        match dim {
            "2d" => {
                n.transform_3d = None;
                n.transform_2d = Some(Transform2DData::default());
            }
            "general" => {
                n.transform_3d = None;
                n.transform_2d = None;
            }
            // "3d": keep the default 3D transform from `node`.
            _ => {}
        }
        n
    }

    fn structural_added(added: &[NodeData]) -> toml::Table {
        let values: Vec<toml::Value> = added
            .iter()
            .map(|n| toml::Value::try_from(n).unwrap())
            .collect();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "structural".into(),
            toml::Value::Table(table(&[("added_nodes", toml::Value::Array(values))])),
        );
        overrides
    }

    /// A `dimension` key in the root override delta is rejected: a node's kind is
    /// defined solely by its source file and is not overridable.
    #[test]
    fn override_dimension_key_rejected_root() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![node_dim(0x10, "Root", None, "3d")],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut overrides = toml::Table::new();
        overrides.insert("dimension".into(), "general".into());
        inst.overrides = Some(overrides);
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(err, NodeError::DimensionNotOverridable { node } if node == inst.id),
            "got {err:?}"
        );
    }

    /// A `dimension` key in a descendant (`nodes.<uuid>`) override delta is
    /// likewise rejected, naming the targeted node.
    #[test]
    fn override_dimension_key_rejected_descendant() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![
                node_dim(0x10, "Root", None, "3d"),
                node_dim(0x11, "Child", Some(0x10), "3d"),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let child_key = Uuid::from_u128(0x11).to_string();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[("dimension", "2d".into())])),
            )])),
        );
        inst.overrides = Some(overrides);
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(err, NodeError::DimensionNotOverridable { node } if node == Uuid::from_u128(0x11)),
            "got {err:?}"
        );
    }

    /// A `transform_3d` override targeting a general descendant is a load error.
    #[test]
    fn override_transform_on_general_node_rejected() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![
                node_dim(0x10, "Root", None, "3d"),
                node_dim(0x11, "Logic", Some(0x10), "general"),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let child_key = Uuid::from_u128(0x11).to_string();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[(
                    "transform_3d",
                    toml::Value::Table(table(&[(
                        "position",
                        toml::Value::Array(vec![1.0.into(), 2.0.into(), 3.0.into()]),
                    )])),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(
                err,
                NodeError::InvalidTransformOverride { node, ref detail, .. }
                    if node == Uuid::from_u128(0x11) && detail == "transform_3d"
            ),
            "got {err:?}"
        );
    }

    /// A cross-dimension transform override (`transform_3d` on a 2D node) is a
    /// load error.
    #[test]
    fn override_cross_dimension_transform_rejected() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![
                node_dim(0x10, "Root", None, "2d"),
                node_dim(0x11, "Child", Some(0x10), "2d"),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let child_key = Uuid::from_u128(0x11).to_string();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[(
                    "transform_3d",
                    toml::Value::Table(table(&[(
                        "position",
                        toml::Value::Array(vec![1.0.into(), 2.0.into(), 3.0.into()]),
                    )])),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(
                err,
                NodeError::InvalidTransformOverride { ref detail, ref node_kind, .. }
                    if detail == "transform_3d" && node_kind == "2d"
            ),
            "got {err:?}"
        );
    }

    /// A `transform_2d` override on a 2D descendant applies exactly as before.
    #[test]
    fn override_transform_2d_on_2d_node_applies() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![
                node_dim(0x10, "Root", None, "2d"),
                node_dim(0x11, "Child", Some(0x10), "2d"),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        inst.dimension = Some("2d".to_string());
        inst.transform_3d = None;
        inst.transform_2d = Some(Transform2DData::default());
        let child_key = Uuid::from_u128(0x11).to_string();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[(
                    "transform_2d",
                    toml::Value::Table(table(&[(
                        "position",
                        toml::Value::Array(vec![4.0.into(), 5.0.into()]),
                    )])),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let child = result.nodes.iter().find(|n| n.name == "Child").unwrap();
        assert_eq!(child.transform_2d.as_ref().unwrap().position, [4.0, 5.0]);
    }

    /// A `transform_3d` override on a 3D descendant applies exactly as before.
    #[test]
    fn override_transform_3d_on_3d_node_applies() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![
                node_dim(0x10, "Root", None, "3d"),
                node_dim(0x11, "Child", Some(0x10), "3d"),
            ],
        };
        let mut inst = instance_of("p", 0xF0);
        let child_key = Uuid::from_u128(0x11).to_string();
        let mut overrides = toml::Table::new();
        overrides.insert(
            "nodes".into(),
            toml::Value::Table(table(&[(
                child_key.as_str(),
                toml::Value::Table(table(&[(
                    "transform_3d",
                    toml::Value::Table(table(&[(
                        "position",
                        toml::Value::Array(vec![7.0.into(), 8.0.into(), 9.0.into()]),
                    )])),
                )])),
            )])),
        );
        inst.overrides = Some(overrides);
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let child = result.nodes.iter().find(|n| n.name == "Child").unwrap();
        assert_eq!(
            child.transform_3d.as_ref().unwrap().position,
            [7.0, 8.0, 9.0]
        );
    }

    /// An added *general* node under a dimensional (3D) instance root is allowed:
    /// a general node's parent may be any kind.
    #[test]
    fn added_general_under_dimensional_root_ok() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![node_dim(0x10, "Root", None, "3d")],
        };
        let mut inst = instance_of("p", 0xF0);
        let added = node_dim(0x30, "Logic", None, "general");
        inst.overrides = Some(structural_added(&[added]));
        let result =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap();
        let logic = result.nodes.iter().find(|n| n.name == "Logic").unwrap();
        assert_eq!(logic.parent, Some(inst.id));
    }

    /// An added *dimensional* (3D) node under a general instance root is rejected:
    /// a general node's children must all be general.
    #[test]
    fn added_dimensional_under_general_root_rejected() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![node_dim(0x10, "Root", None, "general")],
        };
        let mut inst = instance_of("p", 0xF0);
        inst.dimension = Some("general".to_string());
        inst.transform_3d = None;
        let added = node_dim(0x30, "Box", None, "3d");
        inst.overrides = Some(structural_added(&[added]));
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(err, NodeError::InvalidDimensionEdge { .. }),
            "got {err:?}"
        );
    }

    /// An added node of a *different* dimension than a dimensional root is
    /// rejected: two dimensional nodes on an edge must share a dimension.
    #[test]
    fn added_cross_dimension_node_rejected() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![node_dim(0x10, "Root", None, "3d")],
        };
        let mut inst = instance_of("p", 0xF0);
        let added = node_dim(0x30, "Sprite", None, "2d");
        inst.overrides = Some(structural_added(&[added]));
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(err, NodeError::InvalidDimensionEdge { .. }),
            "got {err:?}"
        );
    }

    /// An added node missing the `dimension` key in an instance file is a load
    /// error.
    #[test]
    fn added_node_missing_dimension_rejected() {
        let source = NodeFile {
            header: strict_header(),
            nodes: vec![node_dim(0x10, "Root", None, "3d")],
        };
        let mut inst = instance_of("p", 0xF0);
        let mut added = node(0x30, "Extra", None);
        added.dimension = None;
        inst.overrides = Some(structural_added(&[added]));
        let err =
            expand_instance(&inst, &source, &mut no_resolver(), &mut HashSet::new()).unwrap_err();
        assert!(
            matches!(err, NodeError::MissingDimension(id) if id == Uuid::from_u128(0x30)),
            "got {err:?}"
        );
    }
}
