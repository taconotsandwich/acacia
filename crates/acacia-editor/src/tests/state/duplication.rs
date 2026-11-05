use super::*;

#[test]
fn selection_tool_and_asset_refresh_do_not_dirty_world() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "main.acacia",
        "acacia.node.nodeasset",
        "assets/worlds/main.acacia",
    )]);

    state.select_node(&root_id);
    state.activate_tool("move").unwrap();
    state.set_assets(vec![AssetEntry::new(
        "asset-2",
        "player.cs",
        "acacia.asset.script",
        "assets/scripts/csharp/player.cs",
    )]);

    assert!(!state.snapshot().is_world_dirty);
}

#[test]
fn duplicate_selected_node_creates_sibling_and_can_redo() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(Uuid::new_v4().to_string(), "Camera").with_parent_id(Some(root_id)),
    ]);
    let original_id = state.snapshot().nodes[0].id.clone();

    let camera_id = state.snapshot().nodes[1].id.clone();
    state.select_node(&camera_id);
    state.duplicate_selected_node();
    let duplicate_snapshot = state.snapshot();

    assert_eq!(duplicate_snapshot.nodes.len(), 3);
    assert_eq!(duplicate_snapshot.selected_node_name, "Camera Copy");

    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 2);

    state.redo();
    assert_eq!(state.snapshot().nodes.len(), 3);
    assert_eq!(state.snapshot().selected_node_name, "Camera Copy");
    assert_ne!(original_id, state.snapshot().selected_node_id);
}

#[test]
fn create_without_selection_adds_new_world_root() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);

    state.create_node();
    let snapshot = state.snapshot();

    assert_eq!(snapshot.nodes.len(), 2);
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .filter(|node| node.parent_id.is_none())
            .count(),
        2
    );
    assert!(
        snapshot
            .nodes
            .iter()
            .any(|node| node.id == snapshot.selected_node_id && node.parent_id.is_none())
    );
}

#[test]
fn duplicate_root_creates_second_top_level_root_with_same_local_transform() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root").with_transform(
            [2.5, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [1.0, 1.0, 1.0],
        ),
        Node::new(child_id, "Child").with_parent_id(Some(root_id.clone())),
    ]);

    state.select_node(&root_id);
    state.duplicate_selected_node();
    let snapshot = state.snapshot();

    assert_eq!(snapshot.nodes.len(), 4);
    // Duplicating a root must yield a SECOND top-level root (sibling), not a
    // child of the original -- a child would compound the original's
    // transform onto the duplicate's own local transform.
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .filter(|node| node.parent_id.is_none())
            .count(),
        2
    );
    let copied_root = snapshot
        .nodes
        .iter()
        .find(|node| node.name == "Root Copy")
        .unwrap();
    assert!(copied_root.parent_id.is_none());
    assert_eq!(copied_root.position, [2.5, 0.0, 0.0]);
    assert!(snapshot.nodes.iter().any(|node| {
        node.name == "Child" && node.parent_id.as_deref() == Some(copied_root.id.as_str())
    }));
}

#[test]
fn duplicate_nodes_copies_multiple_siblings_in_one_command() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(a.clone(), "A")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(b.clone(), "B")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
    ]);
    let before = state.snapshot().nodes;

    let new_ids = state.duplicate_nodes(&[a.as_str(), b.as_str()]);
    assert_eq!(new_ids.len(), 2, "both siblings are copied");
    // Fresh ids, distinct from either source.
    assert!(new_ids.iter().all(|id| id != &a && id != &b));

    let snapshot = state.snapshot();
    assert_eq!(snapshot.nodes.len(), 5);
    let copy_a = snapshot
        .nodes
        .iter()
        .find(|node| node.id == new_ids[0])
        .unwrap();
    let copy_b = snapshot
        .nodes
        .iter()
        .find(|node| node.id == new_ids[1])
        .unwrap();
    // Names follow the single-node "Copy" rule.
    assert_eq!(copy_a.name, "A Copy");
    assert_eq!(copy_b.name, "B Copy");
    // Each copy is a sibling of its source (child of root) with a distinct order
    // after the existing siblings (the second copy sees the first in the working
    // set, so it does not land on top of it).
    assert_eq!(copy_a.parent_id.as_deref(), Some(root.as_str()));
    assert_eq!(copy_b.parent_id.as_deref(), Some(root.as_str()));
    assert_eq!(copy_a.order, 2);
    assert_eq!(copy_b.order, 3);
    // The last new root is the active selection.
    assert_eq!(snapshot.selected_node_id, new_ids[1]);
    // The whole batch of fresh copy roots becomes the multi-selection set (the
    // hierarchy highlights them and a follow-up Duplicate/Delete acts on all of
    // them), with the last copy as the active member.
    assert_eq!(snapshot.selected_node_ids, new_ids);
    assert_eq!(state.selected_node_ids(), new_ids.as_slice());

    // The whole batch collapses into a single undoable command.
    assert!(snapshot.can_undo);
    state.undo();
    assert_eq!(
        state.snapshot().nodes,
        before,
        "one undo restores the pre-op tree exactly"
    );
    state.redo();
    assert_eq!(
        state.snapshot().nodes.len(),
        5,
        "one redo re-creates every copy"
    );
}

#[test]
fn duplicate_nodes_collapses_overlapping_descendant_selection() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let parent = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(parent.clone(), "Parent")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(child.clone(), "Child")
            .with_parent_id(Some(parent.clone()))
            .with_order(0),
    ]);

    // Selecting both a node and one of its descendants duplicates the subtree
    // once -- the ancestor's copy already reproduces the descendant.
    let new_ids = state.duplicate_nodes(&[parent.as_str(), child.as_str()]);
    assert_eq!(
        new_ids.len(),
        1,
        "only the parent subtree root is duplicated"
    );

    let snapshot = state.snapshot();
    // Original 3 + copied subtree (parent + child) = 5, not 6.
    assert_eq!(snapshot.nodes.len(), 5);
    let copy_root = snapshot
        .nodes
        .iter()
        .find(|node| node.id == new_ids[0])
        .unwrap();
    assert_eq!(copy_root.name, "Parent Copy");
    assert_eq!(copy_root.parent_id.as_deref(), Some(root.as_str()));
    // The copied child is remapped under the copy root (not the original parent).
    assert!(snapshot.nodes.iter().any(|node| {
        node.name == "Child" && node.parent_id.as_deref() == Some(copy_root.id.as_str())
    }));
    // The original parent keeps exactly its one original child.
    assert_eq!(
        snapshot
            .nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(parent.as_str()))
            .count(),
        1
    );
}

#[test]
fn duplicate_nodes_gives_same_named_siblings_distinct_copy_names() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(a.clone(), "Node")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(b.clone(), "Node")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
    ]);

    let new_ids = state.duplicate_nodes(&[a.as_str(), b.as_str()]);
    let snapshot = state.snapshot();
    let names = new_ids
        .iter()
        .map(|id| {
            snapshot
                .nodes
                .iter()
                .find(|node| &node.id == id)
                .unwrap()
                .name
                .clone()
        })
        .collect::<Vec<_>>();
    // The second copy cannot reuse "Node Copy" (the first copy is already in the
    // working set), so it falls through to the next free duplicate name.
    assert_eq!(
        names,
        vec!["Node Copy".to_string(), "Node Copy 2".to_string()]
    );
}

#[test]
fn duplicate_nodes_remaps_each_subtree_independently() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let a_child = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    let b_child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(a.clone(), "A")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(a_child.clone(), "AChild")
            .with_parent_id(Some(a.clone()))
            .with_order(0),
        Node::new(b.clone(), "B")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
        Node::new(b_child.clone(), "BChild")
            .with_parent_id(Some(b.clone()))
            .with_order(0),
    ]);

    let new_ids = state.duplicate_nodes(&[a.as_str(), b.as_str()]);
    assert_eq!(new_ids.len(), 2);
    let snapshot = state.snapshot();
    assert_eq!(snapshot.nodes.len(), 9, "5 original + 4 copies");

    let copy_a = &new_ids[0];
    let copy_b = &new_ids[1];
    // Each copied child lands under its OWN new root with a fresh id -- the two
    // subtrees' id-remaps never cross-contaminate.
    let a_child_copy = snapshot
        .nodes
        .iter()
        .find(|node| node.name == "AChild" && node.parent_id.as_deref() == Some(copy_a.as_str()))
        .unwrap();
    let b_child_copy = snapshot
        .nodes
        .iter()
        .find(|node| node.name == "BChild" && node.parent_id.as_deref() == Some(copy_b.as_str()))
        .unwrap();
    assert_ne!(a_child_copy.id, a_child);
    assert_ne!(b_child_copy.id, b_child);
}

#[test]
fn duplicate_nodes_ignores_unknown_ids() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root.clone(), "Root")]);
    let before = state.snapshot().nodes;

    let new_ids = state.duplicate_nodes(&["does-not-exist"]);
    assert!(new_ids.is_empty());
    assert_eq!(state.snapshot().nodes, before);
    assert!(!state.snapshot().can_undo);
}
