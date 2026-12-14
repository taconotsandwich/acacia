use super::*;
use crate::{NodeData, NodeHeader, NodeSettings};

fn sample_node_file() -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: acacia_core::__private::fresh_uuid(),
            name: "policy".to_string(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: acacia_core::__private::fresh_uuid(),
            name: "root".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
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
    }
}

#[test]
fn filters_only_explicit_component_identities() {
    let mut policy = NodeLoadPolicy::default();
    policy.ignore_component_identity("Presentation");
    let mut node_file = sample_node_file();

    assert_eq!(policy.filter_node_file(&mut node_file), ["Presentation"]);
    assert!(!node_file.nodes[0].components.contains_key("Presentation"));
    assert!(node_file.nodes[0].components.contains_key("Simulation"));
}

#[test]
fn apply_node_load_policy_filters_only_when_resource_is_present() {
    let mut world = World::new();
    let mut without_policy = sample_node_file();
    assert!(apply_node_load_policy(&world, &mut without_policy).is_empty());
    assert!(without_policy.nodes[0].components.contains_key("Presentation"));

    let mut policy = NodeLoadPolicy::default();
    policy.ignore_component_identity("Presentation");
    world.insert_resource(policy);

    let mut with_policy = sample_node_file();
    let ignored = apply_node_load_policy(&world, &mut with_policy);
    assert_eq!(ignored, ["Presentation"]);
    assert!(!with_policy.nodes[0].components.contains_key("Presentation"));
    assert!(with_policy.nodes[0].components.contains_key("Simulation"));
}
