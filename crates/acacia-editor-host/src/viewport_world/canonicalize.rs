use std::collections::HashMap;
use std::path::Path;

use acacia_asset::{ImportTarget, ProjectNodeInstanceSourceResolver, ResolvedNodeInstanceSource};
use acacia_node::{
    NodeComponentRegistry, NodeError, NodeFile, NodeInstanceResolver, expand_all_instances,
};

pub fn canonicalize_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let (mut out, issues) = acacia_node::canonicalize_node_components(node_file, registry);
    let mut warnings: Vec<String> = issues
        .into_iter()
        .map(|issue| format!("Skipped {issue}."))
        .collect();
    for node in &mut out.nodes {
        if !keep_scripts && !node.scripts.is_empty() {
            warnings.push(format!(
                "Scripts on '{}' are not executed in the Viewport.",
                node.name
            ));
            node.scripts = acacia_binary::Table::new();
        }
    }
    (out, warnings)
}

pub fn canonicalize_project_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    project_root: &Path,
) -> Result<(NodeFile, Vec<String>), String> {
    let mut resolver = ProjectRegistryResolver::open(project_root, ImportTarget::default())
        .map_err(|error| format!("project import store load failed: {error}"))?;
    canonicalize_with_resolver(node_file, registry, keep_scripts, &mut resolver)
}

fn canonicalize_with_resolver(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    resolver: &mut ProjectRegistryResolver,
) -> Result<(NodeFile, Vec<String>), String> {
    let (expanded, metas) = expand_all_instances(node_file.clone(), resolver)
        .map_err(|err| format!("node instance expansion failed: {err}"))?;
    let (out, mut warnings) = canonicalize_node_file(&expanded, registry, keep_scripts);
    for meta in metas {
        warnings.extend(meta.warnings);
    }
    Ok((out, warnings))
}

#[cfg(all(
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-ui"
))]
pub(crate) fn load_project_node_file(
    project_root: &Path,
    source_path: &str,
    registry: &NodeComponentRegistry,
) -> Result<(NodeFile, Vec<String>), String> {
    let mut resolver = ProjectRegistryResolver::open(project_root, ImportTarget::default())
        .map_err(|error| format!("project import store load failed: {error}"))?;
    let source = resolver
        .resolve(source_path)
        .map_err(|error| error.to_string())?;
    canonicalize_with_resolver(&source, registry, false, &mut resolver)
}

/// Resolves node `instance` source paths against one immutable project-import
/// generation, keeping registry entries and imported Node artifacts together.
struct ProjectRegistryResolver {
    source_resolver: ProjectNodeInstanceSourceResolver,
    cache: HashMap<String, NodeFile>,
}

impl ProjectRegistryResolver {
    fn open(project_root: &Path, target: ImportTarget) -> Result<Self, std::io::Error> {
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
        let source = self
            .source_resolver
            .resolve(source_path)
            .map_err(NodeError::Io)?;
        let node_file = match source {
            ResolvedNodeInstanceSource::AuthoredToml(source) => {
                acacia_node::parse_node_file(&source)?
            }
            ResolvedNodeInstanceSource::ImportedPacked(bytes) => {
                acacia_node::binary::read_binary(&bytes)?
            }
        };
        self.cache
            .insert(source_path.to_string(), node_file.clone());
        Ok(node_file)
    }
}

#[cfg(test)]
#[path = "../tests/viewport_world/canonicalize/mod.rs"]
mod tests;
