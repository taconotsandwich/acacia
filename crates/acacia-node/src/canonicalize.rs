//! Rewrites authored component tables into the stable descriptor-id form.
//!
//! Players decode only descriptor-id component keys (`fields = { <field-id> =
//! ... }`); authored TOML uses human-readable component names with named
//! fields. Every producer of player-visible node data — the build's node
//! packer and the editor's viewport loader — canonicalizes through here so
//! the two agree on the wire form.

use acacia_api_desc::{DescriptorId, DescriptorKey};

use crate::file::{component_storage_key, encode_component_payload, NodeFile};
use crate::registry::NodeComponentRegistry;

/// Rewrite every name-keyed component on every node to its descriptor-id
/// storage form. Keys that already parse as descriptor ids pass through
/// unchanged. Components with no registered descriptor, or whose authored
/// fields violate the descriptor schema, are left out of the result and
/// reported as issues; callers decide whether issues warn (viewport) or
/// fail (build).
pub fn canonicalize_node_components(
    node_file: &NodeFile,
    registry: &NodeComponentRegistry,
) -> (NodeFile, Vec<String>) {
    let mut issues = Vec::new();
    let mut out = node_file.clone();
    for node in &mut out.nodes {
        let mut canonical = acacia_binary::Table::new();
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
                        Err(err) => {
                            issues.push(format!("component '{name}' on '{}': {err}", node.name));
                        }
                    }
                }
                None => issues.push(format!(
                    "component '{name}' on '{}': no runtime descriptor registered",
                    node.name
                )),
            }
        }
        node.components = canonical;
    }
    (out, issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::file::{NodeData, NodeHeader, NodeSettings};
    use uuid::Uuid;

    fn node_file_with(components: acacia_binary::Table) -> NodeFile {
        NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "World".to_string(),
                format_version: crate::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "Actor".to_string(),
                order: 0,
                parent: None,
                dimension: None,
                #[cfg(feature = "dimension-3d")]
                transform_3d: None,
                #[cfg(feature = "dimension-2d")]
                transform_2d: None,
                components,
                scripts: acacia_binary::Table::new(),
                refs: Default::default(),
                instance: None,
                overrides: None,
            }],
        }
    }

    #[derive(serde::Serialize, serde::Deserialize)]
    struct Health {
        current: i64,
    }

    fn registry_with_health() -> NodeComponentRegistry {
        let mut registry = NodeComponentRegistry::new();
        registry.register_with_fields::<Health>(
            "Health",
            vec![acacia_api_desc::FieldDescriptor::new(
                "current",
                acacia_api_desc::FieldType::I64,
            )],
        );
        registry
    }

    #[test]
    fn canonicalize_rewrites_names_to_descriptor_ids() {
        let mut components = acacia_binary::Table::new();
        let mut health = acacia_binary::Table::new();
        health.insert("current".to_string(), acacia_binary::Value::Integer(3));
        components.insert(
            "Health".to_string(),
            acacia_binary::Value::Table(health),
        );

        let registry = registry_with_health();
        let (out, issues) = canonicalize_node_components(&node_file_with(components), &registry);

        assert!(issues.is_empty(), "unexpected issues: {issues:?}");
        let (key, payload) = out.nodes[0].components.iter().next().unwrap();
        let descriptor_id = key
            .parse::<DescriptorId>()
            .expect("canonical component keys must be descriptor ids");
        assert_eq!(
            descriptor_id,
            registry.get_by_name("Health").unwrap().descriptor.id
        );
        let decoded = crate::file::try_decode_component_payload(key, payload)
            .expect("canonical payloads must follow the stable fields schema");
        let fields = crate::file::decode_component_fields(
            &registry.get_by_name("Health").unwrap().component_descriptor,
            &decoded.fields,
        )
        .unwrap();
        assert_eq!(fields.get("current"), Some(&acacia_binary::Value::Integer(3)));
    }

    #[test]
    fn canonicalize_reports_unknown_components() {
        let mut components = acacia_binary::Table::new();
        components.insert(
            "Missing".to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );

        let (out, issues) =
            canonicalize_node_components(&node_file_with(components), &NodeComponentRegistry::new());

        assert!(out.nodes[0].components.is_empty());
        assert_eq!(
            issues,
            vec!["component 'Missing' on 'Actor': no runtime descriptor registered".to_string()]
        );
    }

    #[test]
    fn canonicalize_reports_undeclared_fields() {
        let mut components = acacia_binary::Table::new();
        let mut health = acacia_binary::Table::new();
        health.insert("bogus".to_string(), acacia_binary::Value::Integer(1));
        components.insert(
            "Health".to_string(),
            acacia_binary::Value::Table(health),
        );

        let registry = registry_with_health();
        let (out, issues) = canonicalize_node_components(&node_file_with(components), &registry);

        assert!(out.nodes[0].components.is_empty());
        assert_eq!(issues.len(), 1);
        assert!(
            issues[0].contains("undeclared field"),
            "schema violations must be reported: {issues:?}"
        );
    }
}
