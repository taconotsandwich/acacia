//! Resolution of node-file `instance` source paths, shared by every consumer
//! that expands `instance = <path>` nodes: the editor state layer, the viewport
//! and thumbnail worlds, play mode, and packed game builds.
//!
//! The lookup that turns a registered imported asset path into exact cached
//! bytes, and the project-relative security check the authored-path branch
//! enforces, live here so every consumer resolves identically. The typed result
//! tells callers whether to parse authored TOML or packed Node bytes while this
//! module stays free of any `acacia-node` dependency (which would form a cycle).

use alloc::string::String;
use alloc::vec::Vec;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::io;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use std::path::{Component, Path};

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::{ImportTarget, ProjectImportStore};

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
mod project_registry;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub use project_registry::ProjectNodeInstanceSourceResolver;

/// The one source representation selected for a node-file instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolvedNodeInstanceSource {
    AuthoredToml(String),
    ImportedPacked(Vec<u8>),
}

/// Resolve a node-file `instance` source path to its exact representation.
///
/// A literal `.acacia` path is authored TOML read from `project_root`. Every
/// other path, including primary imported assets and `#` fragments, must match
/// a registered asset and resolves to the exact packed artifact recorded by the
/// current import manifest for the requested target and
/// [`acacia_core::AssetId`].
///
/// The file part (everything before any `#`) must stay inside the project:
/// absolute paths and `..` components are rejected, matching acacia-node's own
/// project resolver. The check applies to the file part of a fragment path too.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn resolve_node_instance_source(
    project_root: &Path,
    store: &ProjectImportStore,
    target: &ImportTarget,
    source_path: &str,
) -> Result<ResolvedNodeInstanceSource, io::Error> {
    let (file_part, has_fragment) = source_path
        .split_once('#')
        .map_or((source_path, false), |(file, _)| (file, true));
    reject_non_project_relative(source_path, file_part)?;
    if !has_fragment
        && Path::new(file_part)
            .extension()
            .and_then(|extension| extension.to_str())
            == Some("acacia")
    {
        return std::fs::read_to_string(project_root.join(file_part))
            .map(ResolvedNodeInstanceSource::AuthoredToml);
    }
    read_imported_node_output(store, target, source_path)
        .map(ResolvedNodeInstanceSource::ImportedPacked)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn read_imported_node_output(
    store: &ProjectImportStore,
    target: &ImportTarget,
    source_path: &str,
) -> Result<Vec<u8>, io::Error> {
    let asset_id = store
        .registry()
        .lookup_by_path(source_path)
        .map(|asset| asset.id())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("no registered asset for imported node source '{source_path}'"),
            )
        })?;
    let manifest = store.manifest(target).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("no import manifest for imported node source '{source_path}'"),
        )
    })?;
    let record = manifest
        .record_for_output(asset_id)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "import manifest has no output for imported node source '{source_path}' ({asset_id}) in target '{}'",
                    target.cache_key()
                ),
            )
        })?;
    let output = record
        .outputs
        .iter()
        .find(|output| output.asset_id == asset_id)
        .expect("record_for_output returned the owning record");
    if output.type_name != "acacia.node.nodeasset" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "imported node source '{source_path}' resolves to output type '{}' instead of 'Node'",
                output.type_name
            ),
        ));
    }
    store
        .read_output(target, asset_id)
        .map_err(|error| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "cannot read imported node source '{source_path}' from project import store ({error})"
                ),
            )
        })?
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "project import store has no bytes for imported node source '{source_path}' ({asset_id})"
                ),
            )
        })
}

/// Reject a source path whose file part escapes the project: absolute paths and
/// any `..` component are refused with the same message acacia-node's project
/// resolver uses, so a misdirected instance path fails identically here.
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn reject_non_project_relative(source_path: &str, file_part: &str) -> Result<(), io::Error> {
    let relative = Path::new(file_part);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("instance path '{source_path}' must be project-relative"),
        ));
    }
    Ok(())
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/node_instance/mod.rs"]
mod tests;
