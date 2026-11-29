//! Nodes changing regions, ranks and copies of whole containers.

use super::*;
use crate::session::GraphEditing;

#[test]
fn a_transition_stands_inside_a_region_and_a_move_out_of_it_cuts_the_wires() {
    let (_temp, mut session) = created();
    let machine = created_node(&mut session, MACHINE);
    let other = created_node(&mut session, MACHINE);
    enter(&mut session, &machine);
    let a = created_node(&mut session, STEP);
    let b = created_node(&mut session, STEP);
    let edge = connect(&mut session, &a, &b);
    let shown = session.graphs().graph_snapshot().unwrap();
    assert_eq!(shown.region_document().edges[0].id, edge);

    let (a_id, other_id) = (a.id.to_string(), other.id.to_string());
    assert!(session.graphs().graph_node_accepts(&other_id, &a_id));
    assert!(!session.graphs().graph_node_accepts(&a_id, &other_id));
    let before = document(&session);
    let (moved, _) = session
        .graphs_mut()
        .move_graph_node_to_region(&a_id, Some(&other_id));
    assert!(moved.is_success(), "{}", moved.message);
    let after = document(&session);
    assert_eq!(after.node(a.id).unwrap().parent, Some(other.id));
    assert!(after.edges.is_empty());
    assert_eq!(saved(&session), after);

    assert!(session.undo().is_success());
    assert_eq!(document(&session), before);
    assert!(session.redo().is_success());
    assert_eq!(document(&session), after);
}

#[test]
fn a_move_goes_only_where_the_schema_lets_it_stand() {
    let (_temp, mut session) = created();
    let state = created_node(&mut session, STATE);
    let machine = created_node(&mut session, MACHINE);
    let sequence = created_node(&mut session, SEQUENCE);
    let machine_id = machine.id.to_string();
    enter(&mut session, &machine);
    let inner = created_node(&mut session, INNER);
    enter(&mut session, &inner);
    let held = created_node(&mut session, STEP);
    assert!(session.graphs_mut().navigate_graph_region(0).is_success());

    // A state stands only at the top level.
    assert!(
        !session
            .graphs()
            .graph_node_accepts(&machine_id, &state.id.to_string())
    );
    let (refused, _) = session
        .graphs_mut()
        .move_graph_node_to_region(&state.id.to_string(), Some(&machine_id));
    assert!(!refused.is_success());
    // A container cannot go inside itself.
    assert!(
        !session
            .graphs()
            .graph_node_accepts(&inner.id.to_string(), &machine_id)
    );
    let (refused, _) = session
        .graphs_mut()
        .move_graph_node_to_region(&machine_id, Some(&inner.id.to_string()));
    assert!(!refused.is_success());
    assert_eq!(document(&session).node(state.id).unwrap().parent, None);

    // A step that moves out lands one level up and carries nothing else.
    let (out, _) = session
        .graphs_mut()
        .move_graph_node_out(&held.id.to_string());
    assert!(out.is_success(), "{}", out.message);
    assert_eq!(
        document(&session).node(held.id).unwrap().parent,
        Some(machine.id)
    );

    // A container takes what it holds along, and an ordered one ranks arrivals last.
    let (moved, _) = session
        .graphs_mut()
        .move_graph_node_to_region(&held.id.to_string(), Some(&sequence.id.to_string()));
    assert!(moved.is_success(), "{}", moved.message);
    assert_eq!(document(&session).node(held.id).unwrap().order, Some(0));
    assert_eq!(child_ids(&document(&session), sequence.id), [held.id]);
}

#[test]
fn ordered_children_take_the_order_a_drag_gives_and_keep_it_through_a_reopen() {
    crate::initialize_editor_registry();
    let (temp, mut session) = created();
    let sequence = created_node(&mut session, SEQUENCE);
    enter(&mut session, &sequence);
    let at = |session: &mut EditorSession, y: f32| {
        let (made, outcome) = session.graphs_mut().create_graph_node(STEP, 0.0, y);
        assert!(made.is_success(), "{}", made.message);
        outcome
            .unwrap()
            .created
            .into_iter()
            .find_map(|element| match element {
                GraphElementId::Node(id) => Some(id),
                _ => None,
            })
            .unwrap()
    };
    let a = at(&mut session, 0.0);
    let b = at(&mut session, 100.0);
    let c = at(&mut session, 200.0);
    assert_eq!(child_ids(&document(&session), sequence.id), [a, b, c]);
    assert_eq!(document(&session).node(c).unwrap().order, Some(2));

    let (dragged, _) = session
        .graphs_mut()
        .move_graph_node(&c.to_string(), 0.0, -50.0);
    assert!(dragged.is_success(), "{}", dragged.message);
    assert_eq!(child_ids(&document(&session), sequence.id), [c, a, b]);

    assert!(session.undo().is_success());
    let undone = document(&session);
    assert_eq!(child_ids(&undone, sequence.id), [a, b, c]);
    assert_eq!(undone.node(c).unwrap().position, [0.0, 200.0]);
    assert!(session.redo().is_success());
    assert_eq!(child_ids(&document(&session), sequence.id), [c, a, b]);

    let (dragged, _) = session
        .graphs_mut()
        .move_graph_node(&a.to_string(), 0.0, 500.0);
    assert!(dragged.is_success(), "{}", dragged.message);
    assert_eq!(child_ids(&document(&session), sequence.id), [c, b, a]);
    let authored = document(&session);
    assert_eq!(child_ids(&saved(&session), sequence.id), [c, b, a]);

    let asset = session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .asset_id
        .to_string();
    drop(session);
    let project_dir = temp.path().join("sample-project");
    let (mut reopened, _) = EditorSession::open_project(&project_dir).unwrap();
    reopened
        .graphs_mut()
        .replace_graph_schemas(vec![schema()], None);
    let opened = reopened.graphs_mut().open_graph_asset(&asset);
    assert!(opened.is_success(), "{}", opened.message);
    assert_eq!(document(&reopened), authored);
    assert_eq!(child_ids(&document(&reopened), sequence.id), [c, b, a]);
}

#[test]
fn a_container_is_deleted_and_copied_with_everything_inside_it() {
    let (_temp, mut session) = created();
    let state = created_node(&mut session, STATE);
    let machine = created_node(&mut session, MACHINE);
    let other = created_node(&mut session, MACHINE);
    enter(&mut session, &machine);
    let inner = created_node(&mut session, INNER);
    enter(&mut session, &inner);
    created_node(&mut session, STEP);
    assert!(session.graphs_mut().leave_graph_region().is_success());

    session
        .graphs_mut()
        .select_graph_element(Some(GraphElementId::Node(inner.id)), false);
    assert!(session.graphs_mut().copy_graph_selection().is_success());
    assert!(session.graphs_mut().navigate_graph_region(0).is_success());
    enter(&mut session, &other);
    let (pasted, _) = session.graphs_mut().paste_graph_clipboard([40.0, 40.0]);
    assert!(pasted.is_success(), "{}", pasted.message);
    let graph = document(&session);
    let copies = graph.children(Some(other.id));
    assert_eq!(copies.len(), 1);
    assert_ne!(copies[0].id, inner.id);
    assert_eq!(graph.children(Some(copies[0].id)).len(), 1);
    assert_eq!(graph.nodes.len(), 7);

    assert!(session.graphs_mut().navigate_graph_region(0).is_success());
    session
        .graphs_mut()
        .select_graph_element(Some(GraphElementId::Node(state.id)), false);
    assert!(session.graphs_mut().copy_graph_selection().is_success());
    enter(&mut session, &other);
    let (refused, _) = session.graphs_mut().paste_graph_clipboard([40.0, 40.0]);
    assert!(!refused.is_success());

    assert!(session.graphs_mut().navigate_graph_region(0).is_success());
    let before = document(&session);
    let (deleted, _) = session
        .graphs_mut()
        .delete_graph_elements(vec![GraphElementId::Node(machine.id)]);
    assert!(deleted.is_success(), "{}", deleted.message);
    let after = document(&session);
    assert_eq!(after.nodes.len(), before.nodes.len() - 3);
    assert!(after.node(inner.id).is_none());
    assert!(session.undo().is_success());
    assert_eq!(document(&session), before);
}
