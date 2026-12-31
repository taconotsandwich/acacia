use super::*;

#[test]
fn reparent_moves_child_and_updates_order() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let parent_a = Uuid::new_v4().to_string();
    let parent_b = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(parent_a.clone(), "ParentA")
            .with_parent_id(Some(root_id.clone()))
            .with_order(0),
        Node::new(parent_b.clone(), "ParentB")
            .with_parent_id(Some(root_id.clone()))
            .with_order(1),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(parent_a.clone()))
            .with_order(0),
        Node::new(Uuid::new_v4().to_string(), "Sibling")
            .with_parent_id(Some(parent_b.clone()))
            .with_order(7),
    ]);

    state.reparent_node(&child_id, Some(&parent_b)).unwrap();
    let snapshot = state.snapshot();
    let child = snapshot.nodes.iter().find(|node| node.id == child_id).unwrap();

    assert_eq!(child.parent_id.as_deref(), Some(parent_b.as_str()));
    assert_eq!(child.order, 8);
    assert!(snapshot.can_undo);
    assert_eq!(snapshot.undo_label, "Reparent Child");
}

#[test]
fn reparent_undo_restores_prior_parent_and_order_then_redo() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let parent_a = Uuid::new_v4().to_string();
    let parent_b = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(parent_a.clone(), "ParentA")
            .with_parent_id(Some(root_id.clone()))
            .with_order(0),
        Node::new(parent_b.clone(), "ParentB")
            .with_parent_id(Some(root_id.clone()))
            .with_order(1),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(parent_a.clone()))
            .with_order(3),
    ]);

    state.reparent_node(&child_id, Some(&parent_b)).unwrap();
    state.undo();
    let restored = state.snapshot();
    let child = restored.nodes.iter().find(|node| node.id == child_id).unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(parent_a.as_str()));
    assert_eq!(child.order, 3);

    state.redo();
    let redone = state.snapshot();
    let child = redone.nodes.iter().find(|node| node.id == child_id).unwrap();
    assert_eq!(child.parent_id.as_deref(), Some(parent_b.as_str()));
    assert_eq!(child.order, 0);
}

#[test]
fn reparent_under_self_is_rejected_without_mutation() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(root_id.clone()))
            .with_order(0),
    ]);
    let before = state.snapshot().nodes;

    let result = state.reparent_node(&child_id, Some(&child_id));

    assert!(matches!(result, Err(EditorStateError::CyclicHierarchy(_))));
    assert_eq!(state.snapshot().nodes, before);
    assert!(!state.snapshot().can_undo);
}

#[test]
fn reparent_under_descendant_is_rejected_without_mutation() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let parent_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    let grandchild_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(parent_id.clone(), "Parent")
            .with_parent_id(Some(root_id.clone()))
            .with_order(0),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(parent_id.clone()))
            .with_order(0),
        Node::new(grandchild_id.clone(), "Grandchild")
            .with_parent_id(Some(child_id.clone()))
            .with_order(0),
    ]);
    let before = state.snapshot().nodes;

    let result = state.reparent_node(&parent_id, Some(&grandchild_id));

    assert!(matches!(result, Err(EditorStateError::CyclicHierarchy(_))));
    assert_eq!(state.snapshot().nodes, before);
    assert!(!state.snapshot().can_undo);
}

#[test]
fn reparent_to_current_parent_is_noop() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(root_id.clone()))
            .with_order(5),
    ]);
    let before = state.snapshot().nodes;

    let result = state.reparent_node(&child_id, Some(&root_id));

    assert!(result.is_ok());
    assert_eq!(state.snapshot().nodes, before);
    assert!(!state.snapshot().can_undo);
}

#[test]
fn reparent_to_root_allows_multiple_world_roots() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(root_id.clone()))
            .with_order(0),
    ]);
    let result = state.reparent_node(&child_id, None);

    assert!(result.is_ok());
    let snapshot = state.snapshot();
    assert!(
        snapshot
            .nodes
            .iter()
            .any(|node| node.id == child_id && node.parent_id.is_none())
    );
    assert!(snapshot.can_undo);
}

#[test]
fn reparent_unknown_child_is_rejected() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root_id.clone(), "Root")]);

    let result = state.reparent_node("missing-id", Some(&root_id));

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidNodeId(id)) if id == "missing-id"
    ));
    assert!(!state.snapshot().can_undo);
}

#[test]
fn reparent_unknown_parent_is_rejected() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_id = Uuid::new_v4().to_string();
    let child_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_id.clone(), "Root"),
        Node::new(child_id.clone(), "Child")
            .with_parent_id(Some(root_id.clone()))
            .with_order(0),
    ]);

    let result = state.reparent_node(&child_id, Some("missing-parent"));

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidParentNodeId(id)) if id == "missing-parent"
    ));
    assert!(!state.snapshot().can_undo);
}

#[test]
fn delete_nodes_removes_multiple_subtrees_in_one_command() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let a_child = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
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
    ]);

    let result = state.delete_nodes(&[a.as_str(), b.as_str()]);
    assert!(result.is_ok());

    let snapshot = state.snapshot();
    let ids = snapshot.nodes.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids, vec![root], "only the root should remain");
    // The whole batch collapses into a single undoable command.
    assert!(snapshot.can_undo);
    state.undo();
    assert_eq!(state.snapshot().nodes.len(), 4);
}

#[test]
fn delete_nodes_collapses_overlapping_descendant_selection() {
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

    // Selecting both a node and one of its descendants deletes the subtree once.
    let result = state.delete_nodes(&[parent.as_str(), child.as_str()]);
    assert!(result.is_ok());
    let ids = state
        .snapshot()
        .nodes
        .iter()
        .map(|node| node.id.clone())
        .collect::<Vec<_>>();
    assert_eq!(ids, vec![root]);
}

#[test]
fn delete_nodes_refuses_to_remove_every_root() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(child.clone(), "Child")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
    ]);
    let before = state.snapshot().nodes;

    let result = state.delete_nodes(&[root.as_str()]);
    assert!(result.is_ok());
    assert_eq!(state.snapshot().nodes, before);
    assert!(!state.snapshot().can_undo);
}

#[test]
fn delete_selected_node_selects_parent_instead_of_clearing_selection() {
    // Finding E29: deleting a node should not leave the hierarchy with
    // nothing selected -- the parent is the natural fallback.
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(child.clone(), "Child")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
    ]);

    state.select_node(&child);
    state.delete_selected_node();

    let snapshot = state.snapshot();
    assert_eq!(snapshot.nodes.len(), 1);
    assert_eq!(snapshot.selected_node_id, root);
}

#[test]
fn delete_selected_node_selects_previous_sibling_when_no_parent_survives() {
    // A deleted root has no surviving ancestor, so the fallback is a
    // sibling at the same level (previous by order, else next).
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root_a = Uuid::new_v4().to_string();
    let root_b = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root_a.clone(), "RootA").with_order(0),
        Node::new(root_b.clone(), "RootB").with_order(1),
    ]);

    state.select_node(&root_b);
    state.delete_selected_node();

    let snapshot = state.snapshot();
    assert_eq!(snapshot.nodes.len(), 1);
    assert_eq!(snapshot.selected_node_id, root_a);
}

#[test]
fn delete_nodes_selects_parent_of_first_target() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let a_child = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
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
    ]);

    let result = state.delete_nodes(&[a.as_str(), b.as_str()]);
    assert!(result.is_ok());

    let snapshot = state.snapshot();
    assert_eq!(snapshot.selected_node_id, root);
}

#[test]
fn move_node_before_reorders_within_parent() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    let c = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(a.clone(), "A")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(b.clone(), "B")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
        Node::new(c.clone(), "C")
            .with_parent_id(Some(root.clone()))
            .with_order(2),
    ]);

    // Move C before A -> the sibling order becomes C, A, B.
    let result = state.move_node(&c, &a, DropPosition::Before);
    assert!(result.is_ok());

    let snapshot = state.snapshot();
    let mut children = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(root.as_str()))
        .collect::<Vec<_>>();
    children.sort_by_key(|node| node.order);
    let order = children.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
    assert_eq!(order, vec![c, a, b]);
}

#[test]
fn move_node_inside_reparents_as_last_child() {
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

    let result = state.move_node(&b, &a, DropPosition::Inside);
    assert!(result.is_ok());

    let snapshot = state.snapshot();
    let b_node = snapshot.nodes.iter().find(|node| node.id == b).unwrap();
    assert_eq!(b_node.parent_id.as_deref(), Some(a.as_str()));
}

#[test]
fn renumbering_keeps_tied_sibling_order_stable() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let parent = Uuid::new_v4().to_string();
    let a = "ffffffff-ffff-4fff-8fff-ffffffffffff".to_string();
    let b = "00000000-0000-4000-8000-000000000001".to_string();
    let moved = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(parent.clone(), "Parent")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(a.clone(), "A")
            .with_parent_id(Some(parent.clone()))
            .with_order(0),
        Node::new(b.clone(), "B")
            .with_parent_id(Some(parent.clone()))
            .with_order(0),
        Node::new(moved.clone(), "Moved")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
    ]);

    state.move_node(&moved, &parent, DropPosition::Inside).unwrap();
    let snapshot = state.snapshot();
    let order = |id: &str| snapshot.nodes.iter().find(|node| node.id == id).unwrap().order;
    assert!(order(&a) < order(&b));
    assert!(order(&b) < order(&moved));

    state.reorder_node(&moved, 0).unwrap();
    let snapshot = state.snapshot();
    let order = |id: &str| snapshot.nodes.iter().find(|node| node.id == id).unwrap().order;
    assert!(order(&moved) < order(&a));
    assert!(order(&a) < order(&b));
}

#[test]
fn move_node_into_own_descendant_is_rejected_as_cycle() {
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
    let before = state.snapshot().nodes;

    // Dropping a node inside its own descendant would create a cycle.
    let result = state.move_node(&parent, &child, DropPosition::Inside);
    assert!(matches!(result, Err(EditorStateError::CyclicHierarchy(_))));
    assert_eq!(state.snapshot().nodes, before);
    assert!(!state.snapshot().can_undo);
}

#[test]
fn move_node_after_reorders_within_parent() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    let c = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(a.clone(), "A")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(b.clone(), "B")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
        Node::new(c.clone(), "C")
            .with_parent_id(Some(root.clone()))
            .with_order(2),
    ]);

    // Move A after C -> the sibling order becomes B, C, A.
    let result = state.move_node(&a, &c, DropPosition::After);
    assert!(result.is_ok());

    let snapshot = state.snapshot();
    let mut children = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(root.as_str()))
        .collect::<Vec<_>>();
    children.sort_by_key(|node| node.order);
    let order = children.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
    assert_eq!(order, vec![b, c, a]);
}

#[test]
fn move_node_across_parents_before_reparents_and_repacks() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let p = Uuid::new_v4().to_string();
    let q = Uuid::new_v4().to_string();
    let x = Uuid::new_v4().to_string();
    let y = Uuid::new_v4().to_string();
    let z = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(p.clone(), "P")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
        Node::new(q.clone(), "Q")
            .with_parent_id(Some(root.clone()))
            .with_order(1),
        Node::new(x.clone(), "X").with_parent_id(Some(p.clone())).with_order(0),
        Node::new(y.clone(), "Y").with_parent_id(Some(p.clone())).with_order(1),
        Node::new(z.clone(), "Z").with_parent_id(Some(q.clone())).with_order(0),
    ]);

    // Move Z (child of Q) before Y (child of P): Z reparents into P at Y's slot.
    let result = state.move_node(&z, &y, DropPosition::Before);
    assert!(result.is_ok());

    let snapshot = state.snapshot();
    let z_node = snapshot.nodes.iter().find(|node| node.id == z).unwrap();
    assert_eq!(z_node.parent_id.as_deref(), Some(p.as_str()));
    let mut p_children = snapshot
        .nodes
        .iter()
        .filter(|node| node.parent_id.as_deref() == Some(p.as_str()))
        .collect::<Vec<_>>();
    p_children.sort_by_key(|node| node.order);
    let order = p_children.iter().map(|node| node.id.clone()).collect::<Vec<_>>();
    assert_eq!(order, vec![x, z, y]);
}

#[test]
fn move_node_before_root_allows_multiple_world_roots() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let root = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(root.clone(), "Root"),
        Node::new(child.clone(), "Child")
            .with_parent_id(Some(root.clone()))
            .with_order(0),
    ]);
    let result = state.move_node(&child, &root, DropPosition::Before);
    assert!(result.is_ok());
    let snapshot = state.snapshot();
    assert!(
        snapshot
            .nodes
            .iter()
            .any(|node| node.id == child && node.parent_id.is_none())
    );
    assert!(snapshot.can_undo);
}

fn graph_state(nodes: Vec<Node>) -> EditorState {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(nodes);
    state
}

#[test]
fn graph_validation_names_the_first_node_whose_ancestors_reach_no_root() {
    let ids: Vec<String> = (0..4).map(|_| Uuid::new_v4().to_string()).collect();
    let [root, leaf, a, b] = [&ids[0], &ids[1], &ids[2], &ids[3]];
    // `leaf` hangs under the cycle of `a` and `b` and comes before both.
    let state = graph_state(vec![
        Node::new(root.clone(), "Root"),
        Node::new(leaf.clone(), "Leaf").with_parent_id(Some(a.clone())),
        Node::new(a.clone(), "A").with_parent_id(Some(b.clone())),
        Node::new(b.clone(), "B").with_parent_id(Some(a.clone())),
    ]);

    assert!(matches!(
        state.to_node_file(),
        Err(EditorStateError::CyclicHierarchy(id)) if id == *leaf
    ));
}

#[test]
fn graph_validation_names_a_node_that_is_its_own_parent() {
    let root = Uuid::new_v4().to_string();
    let own = Uuid::new_v4().to_string();
    let state = graph_state(vec![
        Node::new(root, "Root"),
        Node::new(own.clone(), "Own").with_parent_id(Some(own.clone())),
    ]);

    assert!(matches!(
        state.to_node_file(),
        Err(EditorStateError::CyclicHierarchy(id)) if id == own
    ));
}

#[test]
fn graph_validation_accepts_a_chain_as_deep_as_the_world() {
    let ids: Vec<String> = (0..6).map(|_| Uuid::new_v4().to_string()).collect();
    // Listed leaf first, so every parent comes after its child.
    let nodes = (0..ids.len())
        .rev()
        .map(|place| {
            let parent = place.checked_sub(1).map(|parent| ids[parent].clone());
            Node::new(ids[place].clone(), format!("Link{place}")).with_parent_id(parent)
        })
        .collect();

    assert_eq!(graph_state(nodes).to_node_file().unwrap().nodes.len(), ids.len());
}

#[test]
fn graph_validation_names_a_repeated_id_before_a_missing_parent() {
    let root = Uuid::new_v4().to_string();
    let twice = Uuid::new_v4().to_string();
    let missing = Uuid::new_v4().to_string();
    let state = graph_state(vec![
        Node::new(root.clone(), "Root"),
        Node::new(twice.clone(), "First").with_parent_id(Some(missing.clone())),
        Node::new(twice.clone(), "Second").with_parent_id(Some(root.clone())),
    ]);

    assert!(matches!(
        state.to_node_file(),
        Err(EditorStateError::DuplicateNodeId(id)) if id == twice
    ));

    let orphan = Uuid::new_v4().to_string();
    let state = graph_state(vec![
        Node::new(root, "Root"),
        Node::new(orphan.clone(), "Orphan").with_parent_id(Some(missing.clone())),
    ]);
    assert!(matches!(
        state.to_node_file(),
        Err(EditorStateError::MissingParent { node_id, parent_id }) if node_id == orphan && parent_id == missing
    ));
}
