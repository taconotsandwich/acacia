//! Project-backed [`NodeInstanceResolver`] shared by viewport and play-mode
//! canonicalization.

use std::collections::HashMap;
use std::path::Path;

use acacia_asset::{FailedLoad, ImportTarget, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_node::{NodeError, NodeFile, NodeInstanceResolver};

/// Resolves node `instance` source paths against one immutable project-import
/// generation, so imported Node assets and their registry entries cannot drift
/// while authored `.acacia` paths continue to parse project TOML. An imported
/// Node asset whose bytes do not decode fails its resolve and is kept as a
/// failed load, for the editor to import it again from source.
pub struct ProjectRegistryResolver {
    source_resolver: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
    failed_loads: Vec<FailedLoad>,
}

impl ProjectRegistryResolver {
    pub fn open(project_root: &Path, target: ImportTarget) -> Result<Self, std::io::Error> {
        Ok(Self {
            source_resolver: ProjectNodeInstanceSourceResolver::open(project_root, target)?,
            cache: HashMap::new(),
            failed_loads: Vec::new(),
        })
    }

    /// The imported Node assets that did not decode since the last call.
    pub fn take_failed_loads(&mut self) -> Vec<FailedLoad> {
        std::mem::take(&mut self.failed_loads)
    }
}

impl NodeInstanceResolver for ProjectRegistryResolver {
    fn resolve(&mut self, source_path: &str) -> Result<NodeFile, NodeError> {
        if let Some(existing) = self.cache.get(source_path) {
            return Ok(existing.clone());
        }
        let source = self.source_resolver.resolve(source_path).map_err(NodeError::Io)?;
        let node_file = match source {
            ResolvedNodeInstanceSource::AuthoredToml(source) => acacia_node::parse_node_file(&source)?,
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => {
                acacia_node::binary::read_binary(&bytes).inspect_err(|error| {
                    self.failed_loads
                        .extend(self.source_resolver.failed_load(source_path, error.to_string()));
                })?
            }
        };
        self.cache.insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

#[cfg(test)]
#[path = "tests/node_instances.rs"]
mod tests;
