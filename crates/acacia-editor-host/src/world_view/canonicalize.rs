use std::path::Path;

use acacia_asset::ImportTarget;
use acacia_editor_manifest::ProjectRegistryResolver;
use acacia_node::{NodeComponentRegistry, NodeFile, expand_all_instances};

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

#[cfg(test)]
#[path = "../tests/viewport_world/canonicalize/mod.rs"]
mod tests;
