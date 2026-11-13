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
//! schema = 1                       # required schema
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

pub(super) use acacia_core::__private::collections::{HashMap, HashSet};
pub(super) use alloc::collections::VecDeque;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::format;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::string::{String, ToString};
#[cfg(any(
    feature = "authoring",
    feature = "scripting",
    all(test, feature = "std")
))]
use alloc::vec::Vec;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) use std::path::{Component, Path, PathBuf};

pub(super) use uuid::Uuid;

#[cfg(feature = "scripting")]
use acacia_scripting_core::ScriptReferenceFieldRegistry;
#[cfg(feature = "managed-scripting")]
pub(super) use acacia_scripting_core::field_map::{
    FieldMapResource, canonicalize_authored_script_table,
};

pub(super) use crate::error::NodeError;
#[cfg(feature = "dimension-2d")]
pub(super) use crate::file::TransformData2D;
#[cfg(feature = "dimension-3d")]
pub(super) use crate::file::TransformData3D;
pub(super) use crate::file::{NodeData, NodeFile};
pub(super) use crate::load::{resolve_added_node_dimension, topological_sort};
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub(super) use crate::plugin::NodeDimension;

#[cfg(any(
    feature = "authoring",
    feature = "scripting",
    all(test, feature = "std")
))]
use super::expand::{InstanceRootMeta, expand_all_instances};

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
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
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

/// What brings each authored script layer to the keys its script reads today
/// before node instance layers merge.
#[cfg(feature = "scripting")]
#[derive(Clone, Copy)]
pub struct ScriptSchemas<'a> {
    /// Canonicalizes every managed script table the field map names.
    #[cfg(feature = "managed-scripting")]
    pub field_map: Option<&'a FieldMapResource>,
    /// Moves a value stored under a renamed field's former key to the field's
    /// key, for every script that registered its former keys.
    pub script_fields: &'a ScriptReferenceFieldRegistry,
}

#[cfg(feature = "scripting")]
impl ScriptSchemas<'_> {
    fn normalize(&self, script: &str, table: &mut acacia_binary::Table) -> Result<(), NodeError> {
        #[cfg(feature = "managed-scripting")]
        if let Some(field_map) = self.field_map {
            canonicalize_managed_table(field_map, script, table)?;
        }
        self.script_fields.rename_former_keys(script, table);
        Ok(())
    }

    fn normalize_node_file(&self, node_file: &mut NodeFile) -> Result<(), NodeError> {
        for node in &mut node_file.nodes {
            normalize_node_script_layers(node, &mut |script, table| self.normalize(script, table))?;
        }
        Ok(())
    }
}

/// Expand every node instance once each authored script layer (the file's
/// own nodes, every resolved source, every root or descendant override and
/// every structurally added node) is brought to the keys its script reads
/// today, so a layer authored under a former key overrides the renamed field
/// instead of sitting beside it.
#[cfg(feature = "scripting")]
pub fn expand_all_instances_with_schemas(
    mut node_file: NodeFile,
    resolver: &mut dyn NodeInstanceResolver,
    schemas: ScriptSchemas<'_>,
) -> Result<(NodeFile, Vec<InstanceRootMeta>), NodeError> {
    schemas.normalize_node_file(&mut node_file)?;
    let mut resolver = NormalizingResolver {
        inner: resolver,
        schemas,
    };
    expand_all_instances(node_file, &mut resolver)
}

/// Normalize all script tables and all independently-authored override
/// layers in a raw node file. Unknown script names and unrelated keys are
/// preserved verbatim.
#[cfg(feature = "managed-scripting")]
pub fn normalize_node_file_script_fields(
    node_file: &mut NodeFile,
    field_map: &FieldMapResource,
) -> Result<(), NodeError> {
    for node in &mut node_file.nodes {
        normalize_node_data_script_fields(node, field_map)?;
    }
    Ok(())
}

/// Normalize a single node's authored script table and each independent
/// override or structurally-added-node layer beneath it.
#[cfg(feature = "managed-scripting")]
pub fn normalize_node_data_script_fields(
    node: &mut NodeData,
    field_map: &FieldMapResource,
) -> Result<(), NodeError> {
    normalize_node_script_layers(node, &mut |script, table| {
        canonicalize_managed_table(field_map, script, table)
    })
}

#[cfg(feature = "managed-scripting")]
fn canonicalize_managed_table(
    field_map: &FieldMapResource,
    script: &str,
    table: &mut acacia_binary::Table,
) -> Result<(), NodeError> {
    if let Some(entry) = field_map.get_by_name(script) {
        *table = canonicalize_authored_script_table(table, entry).map_err(|message| {
            NodeError::ScriptFieldNormalization {
                script: script.to_owned(),
                message,
            }
        })?;
    }
    Ok(())
}

/// A step applied to one script's authored table, named by the script.
#[cfg(feature = "scripting")]
pub type ScriptTableFn<'a> =
    dyn FnMut(&str, &mut acacia_binary::Table) -> Result<(), NodeError> + 'a;

/// Run `normalize` on every script table `node` authors: its own scripts, each
/// root or descendant override and each structurally added node, recursively.
#[cfg(feature = "scripting")]
pub fn normalize_node_script_layers(
    node: &mut NodeData,
    normalize: &mut ScriptTableFn<'_>,
) -> Result<(), NodeError> {
    normalize_script_collection(&mut node.scripts, normalize)?;
    if let Some(overrides) = node.overrides.as_mut() {
        normalize_override_layers(overrides, normalize)?;
    }
    Ok(())
}

#[cfg(feature = "scripting")]
fn normalize_script_collection(
    scripts: &mut acacia_binary::Table,
    normalize: &mut ScriptTableFn<'_>,
) -> Result<(), NodeError> {
    for (script, value) in scripts.iter_mut() {
        if let Some(table) = value.as_table_mut() {
            normalize(script, table)?;
        }
    }
    Ok(())
}

#[cfg(feature = "scripting")]
fn normalize_override_layers(
    overrides: &mut acacia_binary::Table,
    normalize: &mut ScriptTableFn<'_>,
) -> Result<(), NodeError> {
    super::types::OverrideDelta::new(Some(overrides))?;
    if let Some(scripts) = overrides
        .get_mut("scripts")
        .and_then(acacia_binary::Value::as_table_mut)
    {
        normalize_script_collection(scripts, normalize)?;
    }
    if let Some(nodes) = overrides
        .get_mut("nodes")
        .and_then(acacia_binary::Value::as_table_mut)
    {
        for node_override in nodes
            .iter_mut()
            .filter_map(|(_, value)| value.as_table_mut())
        {
            if let Some(scripts) = node_override
                .get_mut("scripts")
                .and_then(acacia_binary::Value::as_table_mut)
            {
                normalize_script_collection(scripts, normalize)?;
            }
        }
    }
    if let Some(added_nodes) = overrides
        .get_mut("structural")
        .and_then(acacia_binary::Value::as_table_mut)
        .and_then(|structural| structural.get_mut("added_nodes"))
        .and_then(acacia_binary::Value::as_array_mut)
    {
        for added in added_nodes
            .iter_mut()
            .filter_map(acacia_binary::Value::as_table_mut)
        {
            if let Some(scripts) = added
                .get_mut("scripts")
                .and_then(acacia_binary::Value::as_table_mut)
            {
                normalize_script_collection(scripts, normalize)?;
            }
            if let Some(overrides) = added
                .get_mut("overrides")
                .and_then(acacia_binary::Value::as_table_mut)
            {
                normalize_override_layers(overrides, normalize)?;
            }
        }
    }
    Ok(())
}

#[cfg(feature = "scripting")]
struct NormalizingResolver<'a, 'r> {
    inner: &'r mut dyn NodeInstanceResolver,
    schemas: ScriptSchemas<'a>,
}

#[cfg(feature = "scripting")]
impl NodeInstanceResolver for NormalizingResolver<'_, '_> {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        let mut source = self.inner.resolve(source_path)?;
        self.schemas.normalize_node_file(&mut source)?;
        Ok(source)
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
struct ProjectNodeInstanceResolver {
    project_root: PathBuf,
    cache: HashMap<String, NodeFile>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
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

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl NodeInstanceResolver for ProjectNodeInstanceResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }

        let path = self.source_path(source_path)?;
        let content = std::fs::read_to_string(&path).map_err(NodeError::Io)?;
        let node_file = crate::load::parse_node_file(&content)?;
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}
