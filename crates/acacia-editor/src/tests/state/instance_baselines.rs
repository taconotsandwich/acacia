//! What a snapshot says of the components a node instance's members have in
//! their source, which decides whether a property reads as overridden.

use super::*;
use crate::state::EditorPanelSnapshot;

const SOURCE: &str = "node_asset://typed-child";

/// A plain node and an instance of `source` that sets its own gain.
fn world(source: NodeFile) -> EditorState {
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    attach_world_document(&mut state);
    expand(&mut state, source);
    state
}

/// Expand the world of [`world`] again, its source being `source` now.
fn expand(state: &mut EditorState, source: NodeFile) {
    state.node_asset_sources.insert(SOURCE.to_string(), source);
    state.set_nodes(vec![
        Node::new(plain(), "Plain"),
        instance_node(&instance(), SOURCE, Some(5.0)),
    ]);
}

fn plain() -> String {
    Uuid::from_u128(0xF10).to_string()
}

fn instance() -> String {
    Uuid::from_u128(0xF11).to_string()
}

fn child() -> String {
    acacia_node::remap_descendant_id(Uuid::from_u128(0xF11), Uuid::from_u128(0x702)).to_string()
}

fn source_gain(snapshot: &EditorPanelSnapshot) -> f64 {
    snapshot.instance_baselines.get(&instance()).unwrap()["TypedSample"]["gain"]
        .as_float()
        .unwrap()
}

#[test]
fn a_member_has_the_components_of_its_source_and_a_plain_node_has_none() {
    let snapshot = world(typed_node_asset_file_with_child(100.0)).snapshot();

    assert_eq!(source_gain(&snapshot), 100.0, "the instance's own gain is 5");
    assert!(snapshot.instance_baselines.get(&child()).unwrap().is_empty());
    assert!(snapshot.instance_baselines.get(&plain()).is_none());
}

#[test]
fn a_changed_source_shows_in_the_next_snapshot_and_not_in_an_earlier_one() {
    let mut state = world(typed_node_asset_file_with_child(100.0));
    let earlier = state.snapshot();
    assert_eq!(earlier.instance_baselines, state.snapshot().instance_baselines);

    expand(&mut state, typed_node_asset_file_with_child(20.0));
    let next = state.snapshot();

    assert_eq!((source_gain(&earlier), source_gain(&next)), (100.0, 20.0));
    assert_ne!(earlier.instance_baselines, next.instance_baselines);
}

#[test]
fn a_member_more_or_less_is_a_difference() {
    let mut state = world(typed_node_asset_file(100.0));
    let without = state.snapshot();
    expand(&mut state, typed_node_asset_file_with_child(100.0));
    let with = state.snapshot();

    assert_ne!(without.instance_baselines, with.instance_baselines);
    assert_ne!(with.instance_baselines, without.instance_baselines);
}

#[test]
fn a_source_that_only_moved_has_the_same_components() {
    let mut state = world(typed_node_asset_file_with_child(100.0));
    let earlier = state.snapshot();
    let mut moved = typed_node_asset_file_with_child(100.0);
    moved.nodes[1].transform_3d.as_mut().unwrap().position = [1.0, 2.0, 3.0];
    expand(&mut state, moved);

    assert_eq!(earlier.instance_baselines, state.snapshot().instance_baselines);
}

#[test]
fn a_closed_world_has_no_members() {
    let open = || world(typed_node_asset_file_with_child(100.0));
    let mut closed = open();
    closed.close_world_document();
    let mut replaced = open();
    replaced.set_project("Other", "/tmp/other", "Loaded");

    for state in [closed, replaced] {
        assert!(state.snapshot().instance_baselines.get(&instance()).is_none());
    }
}

#[test]
fn snapshots_of_an_unchanged_world_share_the_components() {
    let state = world(typed_node_asset_file_with_child(100.0));
    let (first, second) = (state.snapshot(), state.snapshot());
    let components = |snapshot: &EditorPanelSnapshot| -> *const acacia_binary::Table {
        snapshot.instance_baselines.get(&instance()).unwrap()
    };

    assert!(std::ptr::eq(components(&first), components(&second)));
}
