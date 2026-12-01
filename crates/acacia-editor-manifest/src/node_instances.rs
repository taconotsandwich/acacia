//! Project-backed [`NodeInstanceResolver`] shared by viewport and play-mode
//! canonicalization.

use std::collections::HashMap;
use std::path::Path;

use acacia_asset::{ImportTarget, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_node::{NodeError, NodeFile, NodeInstanceResolver};

/// Resolves node `instance` source paths against one immutable project-import
/// generation, so imported Node assets and their registry entries cannot drift
/// while authored `.acacia` paths continue to parse project TOML.
pub struct ProjectRegistryResolver {
    source_resolver: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    pub fn open(project_root: &Path, target: ImportTarget) -> Result<Self, std::io::Error> {
        Ok(Self {
            source_resolver: ProjectNodeInstanceSourceResolver::open(project_root, target)?,
            cache: HashMap::new(),
        })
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
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => acacia_node::binary::read_binary(&bytes)?,
        };
        self.cache.insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}
