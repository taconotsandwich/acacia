use std::borrow::Borrow;

use super::*;

const NO_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_SCALE: [f32; 3] = [1.0, 1.0, 1.0];
const FIRST_MOVE: [f32; 3] = [1.0, 2.0, 3.0];
const SECOND_MOVE: [f32; 3] = [4.0, 5.0, 6.0];

/// Where a listed node is held, which two lists agree on when they share it.
fn held_at<N: Borrow<Node>>(node: &N) -> *const Node {
    node.borrow()
}

/// A world of three plain nodes, with their ids.
fn plain_world() -> (EditorState, Vec<String>) {
    let ids: Vec<String> = (0..3).map(|_| Uuid::new_v4().to_string()).collect();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(
        ids.iter()
            .enumerate()
            .map(|(index, id)| Node::new(id.clone(), format!("Node {index}")))
            .collect(),
    );
    (state, ids)
}

/// A world of one plain node and one instance of a node asset, with the
/// plain node's id.
fn instance_world() -> (EditorState, String) {
    let path = "node_asset://typed";
    let plain = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file_with_child(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![Node::new(plain.clone(), "Plain")]);
    state.instantiate_node_asset(path, None).unwrap();
    (state, plain)
}

#[test]
fn a_preview_of_one_node_copies_that_node_and_shares_every_other() {
    let (mut state, ids) = plain_world();
    let before = state.snapshot();

    state
        .set_node_transform_preview(&ids[1], FIRST_MOVE, NO_ROTATION, NO_SCALE)
        .unwrap();

    let after = state.snapshot();
    assert_eq!(held_at(&after.nodes[0]), held_at(&before.nodes[0]));
    assert_eq!(held_at(&after.nodes[2]), held_at(&before.nodes[2]));
    assert_ne!(held_at(&after.nodes[1]), held_at(&before.nodes[1]));
    assert_eq!(after.nodes[1].position, FIRST_MOVE);
    assert_eq!(before.nodes[1].position, [0.0; 3], "a snapshot keeps what it showed");
}

#[test]
fn a_second_preview_of_the_same_node_shares_every_other_and_takes_a_revision_each_time() {
    let (mut state, ids) = plain_world();
    let before = state.snapshot();
    state
        .set_node_transform_preview(&ids[1], FIRST_MOVE, NO_ROTATION, NO_SCALE)
        .unwrap();
    let first = state.snapshot();

    state
        .set_node_transform_preview(&ids[1], SECOND_MOVE, NO_ROTATION, NO_SCALE)
        .unwrap();

    let second = state.snapshot();
    for kept in [0, 2] {
        assert_eq!(held_at(&second.nodes[kept]), held_at(&before.nodes[kept]));
    }
    assert_eq!(first.nodes[1].position, FIRST_MOVE, "a snapshot keeps what it showed");
    assert_eq!(second.nodes[1].position, SECOND_MOVE);
    assert_ne!(first.nodes.revision(), before.nodes.revision());
    assert_ne!(second.nodes.revision(), first.nodes.revision());
    assert_ne!(second.nodes.revision(), before.nodes.revision());
}

#[test]
fn a_world_with_an_instance_shares_its_plain_nodes_and_expands_the_instance_as_before() {
    let (mut state, plain) = instance_world();
    let before = state.snapshot();
    assert!(
        before.nodes.len() > state.nodes.len(),
        "the instance expands into its members"
    );

    state
        .set_node_transform_preview(&plain, FIRST_MOVE, NO_ROTATION, NO_SCALE)
        .unwrap();

    let after = state.snapshot();
    assert_ne!(after.nodes.revision(), before.nodes.revision());
    assert_eq!(after.nodes.len(), before.nodes.len());
    for (was, is) in before.nodes.iter().zip(after.nodes.iter()) {
        assert_eq!(is.id, was.id);
        if is.id == plain {
            let authored = state.nodes.iter().find(|node| node.id == plain).unwrap();
            assert_eq!(
                held_at(is),
                held_at(authored),
                "a plain node is shown as the authored one"
            );
            assert_eq!(is.position, FIRST_MOVE);
        } else {
            assert_eq!(is, was, "a member is expanded to what it was");
        }
    }
}
