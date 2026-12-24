use acacia_binary::{Table, Value};
use acacia_ecs::ComponentTypeId;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;

use super::*;
use crate::{NodeData, NodeHeader, NodeRole, NodeSettings, stable_component_payload};

const REASON: &str = "requires the disabled engine package 'test'";

fn registration(name: &'static str) -> NodeComponentDescriptor {
    NodeComponentDescriptor::new(
        name,
        ComponentTypeId::of::<NodeRole>(),
        Arc::new(|_, _, _| Ok(())),
        Vec::new(),
    )
}

/// The texts a node file may store the component of `registration` under.
fn identities(registration: &NodeComponentDescriptor) -> [String; 3] {
    let descriptor = &registration.descriptor;
    [
        registration.name.to_string(),
        descriptor.key.to_string(),
        descriptor.id.to_string(),
    ]
}

fn with_components(mut node: NodeData, identities: &[&str]) -> NodeData {
    for identity in identities {
        node.components.insert((*identity).into(), Value::Table(Table::new()));
    }
    node
}

fn with_role(mut node: NodeData, role: &str) -> NodeData {
    let (key, payload) =
        stable_component_payload("acacia.core.NodeRole", &[("role", Value::String(role.into()))]).unwrap();
    node.components.insert(key, payload);
    node
}

fn child_of(mut node: NodeData, parent: u128) -> NodeData {
    node.parent = Some(Uuid::from_u128(parent));
    node
}

fn node(id: u128, name: &str) -> NodeData {
    NodeData::general(Uuid::from_u128(id), name)
}

fn file(nodes: Vec<NodeData>) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "policy".into(),
            format_version: crate::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes,
    }
}

/// A shared root over a client node and a server node, each with a child.
fn file_of_both_roles() -> NodeFile {
    file(vec![
        node(10, "World"),
        with_role(child_of(node(20, "Camera"), 10), "client"),
        with_role(child_of(node(30, "Rules"), 10), "server"),
        child_of(node(31, "Spawner"), 30),
        child_of(node(21, "Listener"), 20),
    ])
}

fn names(file: &NodeFile) -> Vec<&str> {
    file.nodes.iter().map(|node| &*node.name).collect()
}

#[test]
fn a_left_out_component_goes_under_each_identity_a_file_stores_it_with() {
    let sprite = registration("Sprite");
    let policy = NodeLoadPolicy::for_server([UnloadedComponent::left_out(&sprite)]);
    let identities = identities(&sprite);
    assert_ne!(identities[0], identities[1]);
    assert_ne!(identities[1], identities[2]);

    for identity in &identities {
        assert!(policy.leaves_out_component(identity));
        let mut file = file(vec![with_components(node(10, "Shared"), &[identity, "Health"])]);

        assert!(policy.remove_components(&mut file).is_empty());

        assert_eq!(file.nodes[0].components.keys().collect::<Vec<_>>(), ["Health"]);
    }
    assert!(!policy.leaves_out_component("Health"));
}

#[test]
fn a_refused_component_is_an_issue_on_every_node_that_has_it() {
    let refused = registration("Tilemap");
    let policy = NodeLoadPolicy::for_client([UnloadedComponent::refused(&refused, REASON.into())]);
    let [name, key, id] = identities(&refused);
    for identity in [&name, &key, &id] {
        assert!(!policy.leaves_out_component(identity));
    }

    let mut file = file(vec![
        with_components(node(10, "Ground"), &[&name]),
        node(11, "Plain"),
        with_components(node(12, "Sky"), &[&id]),
    ]);

    assert_eq!(
        policy.remove_components(&mut file),
        ["Ground", "Sky"].map(|node| format!("component 'Tilemap' on node '{node}' {REASON}"))
    );
}

#[test]
fn a_game_keeps_the_nodes_of_its_own_role_and_the_shared_ones() {
    let registry = NodeComponentRegistry::new();
    for (policy, kept, removed) in [
        (
            NodeLoadPolicy::for_client([]),
            ["World", "Camera", "Listener"],
            [30, 31],
        ),
        (NodeLoadPolicy::for_server([]), ["World", "Rules", "Spawner"], [20, 21]),
    ] {
        let mut file = file_of_both_roles();

        assert_eq!(
            policy.apply(&mut file, &registry).unwrap(),
            removed.map(Uuid::from_u128)
        );
        assert_eq!(names(&file), kept);

        let applied = file.clone();
        assert!(policy.apply(&mut file, &registry).unwrap().is_empty());
        assert_eq!(file, applied);
    }
}

#[test]
fn a_component_the_game_leaves_out_goes_from_the_nodes_it_keeps() {
    let sprite = registration("Sprite");
    let [_, _, id] = identities(&sprite);
    let policy = NodeLoadPolicy::for_server([UnloadedComponent::left_out(&sprite)]);
    let mut file = file(vec![with_components(node(10, "Shared"), &[&id, "Health"])]);

    let removed = policy.apply(&mut file, &NodeComponentRegistry::new()).unwrap();

    assert!(removed.is_empty());
    assert_eq!(file.nodes[0].components.keys().collect::<Vec<_>>(), ["Health"]);
}

#[test]
fn a_refused_component_fails_the_file_even_on_a_node_of_the_other_role() {
    let refused = registration("Tilemap");
    let [_, _, id] = identities(&refused);
    let policy = NodeLoadPolicy::for_client([UnloadedComponent::refused(&refused, REASON.into())]);
    let mut file = file(vec![
        with_role(with_components(node(10, "Rules"), &[&id]), "server"),
        with_components(node(11, "Ground"), &[&id]),
    ]);

    let error = policy.apply(&mut file, &NodeComponentRegistry::new()).unwrap_err();

    assert!(matches!(error, NodeError::DisabledComponent(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        format!("component 'Tilemap' on node 'Rules' {REASON}; component 'Tilemap' on node 'Ground' {REASON}")
    );
}

#[test]
fn a_conflict_of_roles_fails_the_file_with_the_message_of_each() {
    let nodes = vec![
        with_role(node(10, "Rules"), "server"),
        with_role(child_of(node(11, "Camera"), 10), "client"),
        with_role(child_of(node(12, "Broken"), 10), "both"),
    ];
    let expected: Vec<String> = nodes_outside_role(&file(nodes.clone()), RoleScope::Client)
        .issues
        .into_iter()
        .map(|issue| issue.message)
        .collect();
    assert_eq!(expected.len(), 2);

    for policy in [NodeLoadPolicy::for_client([]), NodeLoadPolicy::for_server([])] {
        let error = policy
            .apply(&mut file(nodes.clone()), &NodeComponentRegistry::new())
            .unwrap_err();
        assert!(matches!(error, NodeError::InvalidNodeRole(_)), "{error:?}");
        assert_eq!(error.to_string(), expected.join("; "));
    }
}

#[test]
fn a_world_applies_only_the_policy_it_has() {
    let registry = NodeComponentRegistry::new();
    let mut world = World::new();
    let mut file = file_of_both_roles();
    assert!(apply_node_load_policy(&world, &registry, &mut file).unwrap().is_empty());
    assert_eq!(file, file_of_both_roles());

    world.insert_resource(NodeLoadPolicy::for_client([]));
    assert_eq!(
        apply_node_load_policy(&world, &registry, &mut file).unwrap(),
        [30, 31].map(Uuid::from_u128)
    );
    assert_eq!(names(&file), ["World", "Camera", "Listener"]);

    let mut conflict = self::file(vec![
        with_role(node(10, "Rules"), "server"),
        with_role(child_of(node(11, "Camera"), 10), "client"),
    ]);
    assert!(matches!(
        apply_node_load_policy(&world, &registry, &mut conflict),
        Err(NodeError::InvalidNodeRole(_))
    ));
}
