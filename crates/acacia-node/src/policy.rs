use std::collections::BTreeSet;

use acacia_core::Resource;
use acacia_ecs::World;

use crate::NodeFile;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NodeLoadPolicy {
    ignored_component_identities: BTreeSet<String>,
}

impl NodeLoadPolicy {
    pub fn ignore_component_identity(&mut self, identity: impl Into<String>) {
        self.ignored_component_identities.insert(identity.into());
    }

    pub fn ignores_component(&self, identity: &str) -> bool {
        self.ignored_component_identities.contains(identity)
    }

    pub fn filter_node_file(&self, node_file: &mut NodeFile) -> Vec<String> {
        let mut ignored = BTreeSet::new();
        for node in &mut node_file.nodes {
            node.components.retain(|identity, _| {
                if self.ignores_component(identity) {
                    ignored.insert(identity.to_string());
                    false
                } else {
                    true
                }
            });
        }
        ignored.into_iter().collect()
    }
}

impl Resource for NodeLoadPolicy {}

pub(crate) fn apply_node_load_policy(world: &World, node_file: &mut NodeFile) -> Vec<String> {
    world
        .get_resource::<NodeLoadPolicy>()
        .map(|policy| policy.filter_node_file(node_file))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::{NodeData, NodeHeader, NodeSettings};

    #[test]
    fn filters_only_explicit_component_identities() {
        let mut policy = NodeLoadPolicy::default();
        policy.ignore_component_identity("Presentation");
        let mut node_file = NodeFile {
            header: NodeHeader {
                id: Uuid::new_v4(),
                name: "policy".to_string(),
                format_version: crate::NODE_FILE_FORMAT,
                settings: NodeSettings::default(),
            },
            nodes: vec![NodeData {
                id: Uuid::new_v4(),
                name: "root".to_string(),
                order: 0,
                parent: None,
                dimension: Some("general".to_string()),
                #[cfg(feature = "dimension-3d")]
                transform_3d: None,
                #[cfg(feature = "dimension-2d")]
                transform_2d: None,
                components: acacia_binary::Table::from_iter([
                    (
                        "Presentation".into(),
                        acacia_binary::Value::Table(acacia_binary::Table::new()),
                    ),
                    (
                        "Simulation".into(),
                        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
                            "value".into(),
                            acacia_binary::Value::Integer(1),
                        )])),
                    ),
                ]),
                refs: Default::default(),
                scripts: acacia_binary::Table::new(),
                instance: None,
                overrides: None,
            }],
        };

        assert_eq!(policy.filter_node_file(&mut node_file), ["Presentation"]);
        assert!(!node_file.nodes[0].components.contains_key("Presentation"));
        assert!(node_file.nodes[0].components.contains_key("Simulation"));
    }
}
