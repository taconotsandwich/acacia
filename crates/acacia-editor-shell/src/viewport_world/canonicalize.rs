use std::path::Path;

use acacia_api_desc::{DescriptorId, DescriptorKey};
use acacia_node::file::{component_storage_key, encode_component_payload};
use acacia_node::{expand_project_node_instances, NodeComponentRegistry, NodeFile};

pub fn canonicalize_node_file(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
    keep_scripts: bool,
) -> (NodeFile, Vec<String>) {
    let mut warnings = Vec::new();
    let mut out = node_file.clone();
    for node in &mut out.nodes {
        let mut canonical = toml::Table::new();
        for (name, value) in node.components.iter() {
            if name.parse::<DescriptorId>().is_ok() {
                canonical.insert(name.clone(), value.clone());
                continue;
            }
            let descriptor = registry.get_by_name(name).or_else(|| {
                DescriptorKey::new(name.clone())
                    .ok()
                    .and_then(|key| registry.get_by_descriptor_key(&key))
            });
            match descriptor {
                Some(descriptor) => {
                    match encode_component_payload(&descriptor.component_descriptor, value.clone())
                    {
                        Ok(payload) => {
                            canonical
                                .insert(component_storage_key(descriptor.descriptor.id), payload);
                        }
                        Err(err) => warnings.push(format!(
                            "Skipped component '{name}' on '{}': {err}",
                            node.name
                        )),
                    }
                }
                None => warnings.push(format!(
                    "Skipped component '{name}' on '{}': no runtime descriptor registered.",
                    node.name
                )),
            }
        }
        node.components = canonical;

        if !keep_scripts && !node.scripts.is_empty() {
            warnings.push(format!(
                "Scripts on '{}' are not executed in the Viewport.",
                node.name
            ));
            node.scripts = toml::Table::new();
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
    let (expanded, metas) = expand_project_node_instances(node_file.clone(), project_root)
        .map_err(|err| format!("node instance expansion failed: {err}"))?;
    let (out, mut warnings) = canonicalize_node_file(&expanded, registry, keep_scripts);
    for meta in metas {
        warnings.extend(meta.warnings);
    }
    Ok((out, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_node::{NodeData, NodeHeader, NodeSettings};
    use uuid::Uuid;

    fn node_file(components: toml::Table, scripts: toml::Table) -> NodeFile {
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "Scene".to_string(),
                format_version: 1,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Actor".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                transform_3d: None,
                transform_2d: None,
                components,
                scripts,
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        }
    }

    #[test]
    fn canonicalize_drops_unknown_components_with_warning() {
        let mut components = toml::Table::new();
        components.insert(
            "MissingComponent".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        let registry = NodeComponentRegistry::new();

        let (out, warnings) =
            canonicalize_node_file(&node_file(components, toml::Table::new()), &registry, false);

        assert!(
            out.nodes[0].components.is_empty(),
            "unknown components must not reach the viewport runtime"
        );
        assert!(
            warnings.iter().any(|warning| {
                warning.contains(
                "Skipped component 'MissingComponent' on 'Actor': no runtime descriptor registered."
            )
            }),
            "dropped components must explain why they were skipped"
        );
    }

    #[test]
    fn canonicalize_drops_scripts_unless_requested() {
        let mut scripts = toml::Table::new();
        scripts.insert(
            "Game.Behavior".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        let registry = NodeComponentRegistry::new();
        let scene = node_file(toml::Table::new(), scripts);

        let (out, warnings) = canonicalize_node_file(&scene, &registry, false);
        assert!(out.nodes[0].scripts.is_empty());
        assert!(warnings
            .iter()
            .any(|warning| warning == "Scripts on 'Actor' are not executed in the Viewport."));

        let (out, warnings) = canonicalize_node_file(&scene, &registry, true);
        assert!(!out.nodes[0].scripts.is_empty());
        assert!(warnings.is_empty());
    }
}
