use std::path::Path;

use super::WorldViewError;
use acacia_asset::{FailedLoad, ImportTarget};
use acacia_editor_manifest::ProjectRegistryResolver;
use acacia_node::{NodeComponentRegistry, NodeFile, expand_all_instances, remap_expanded_component_references};

pub fn canonicalize_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let (mut out, issues) = acacia_node::canonicalize_node_components(node_file, registry);
    let mut warnings: Vec<String> = issues.into_iter().map(|issue| format!("Skipped {issue}.")).collect();
    for node in &mut out.nodes {
        if !keep_scripts && !node.scripts.is_empty() {
            warnings.push(format!("Scripts on '{}' are not executed in the Viewport.", node.name));
            node.scripts = acacia_binary::Table::new();
        }
    }
    (out, warnings)
}

/// Expand `node_file`'s instances against the project's imports and
/// canonicalize it. `failed_loads` gains the imported instances that did not
/// decode, for the editor to import them again from source.
pub fn canonicalize_project_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    project_root: &Path,
    failed_loads: &mut Vec<FailedLoad>,
) -> Result<(NodeFile, Vec<String>), WorldViewError> {
    let mut resolver = ProjectRegistryResolver::open(project_root, ImportTarget::default())?;
    let canonical = canonicalize_with_resolver(node_file, registry, keep_scripts, &mut resolver);
    failed_loads.extend(resolver.take_failed_loads());
    canonical
}

fn canonicalize_with_resolver(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
    resolver: &mut ProjectRegistryResolver,
) -> Result<(NodeFile, Vec<String>), WorldViewError> {
    let (mut expanded, metas) = expand_all_instances(node_file.clone(), resolver)?;
    remap_expanded_component_references(&mut expanded, &metas, registry)?;
    let (out, mut warnings) = canonicalize_node_file(&expanded, registry, keep_scripts);
    for meta in metas {
        warnings.extend(meta.warnings);
    }
    Ok((out, warnings))
}

#[cfg(test)]
#[path = "../tests/viewport_world/canonicalize/mod.rs"]
mod tests;
