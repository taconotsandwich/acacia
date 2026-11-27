//! Showing a node asked for by id, from wherever the view stands.

use super::*;
use crate::session::GraphEditing;

/// A step two regions down, with the view back at the top of the document.
fn nested(session: &mut EditorSession) -> (GraphNode, GraphNode, GraphNode) {
    let machine = created_node(session, MACHINE);
    enter(session, &machine);
    let inner = created_node(session, INNER);
    enter(session, &inner);
    let step = created_node(session, STEP);
    assert!(session.graphs_mut().navigate_graph_region(0).is_success());
    (machine, inner, step)
}

fn selection(session: &EditorSession) -> BTreeSet<GraphElementId> {
    session.graphs().graph_snapshot().unwrap().view.selection
}

#[test]
fn revealing_a_node_stands_in_its_region_and_selects_it_alone() {
    let (_temp, mut session) = created();
    let (machine, inner, step) = nested(&mut session);
    let graph = document(&session).id.to_string();
    let other = created_node(&mut session, STATE);
    assert_eq!(
        selection(&session),
        BTreeSet::from([GraphElementId::Node(other.id)])
    );

    let revealed = session
        .graphs_mut()
        .reveal_graph_node(&graph, &step.id.to_string());

    assert!(revealed.is_success(), "{}", revealed.message);
    assert_eq!(region(&session), vec![machine.id, inner.id]);
    assert_eq!(
        selection(&session),
        BTreeSet::from([GraphElementId::Node(step.id)])
    );
    assert_eq!(
        saved(&session),
        document(&session),
        "looking changes no document"
    );
}

#[test]
fn revealing_a_node_moves_up_as_well_as_down() {
    let (_temp, mut session) = created();
    let (machine, inner, step) = nested(&mut session);
    let graph = document(&session).id.to_string();
    enter(&mut session, &machine);
    enter(&mut session, &inner);

    let revealed = session
        .graphs_mut()
        .reveal_graph_node(&graph, &machine.id.to_string());

    assert!(revealed.is_success(), "{}", revealed.message);
    assert_eq!(region(&session), Vec::<NodeId>::new());
    assert_eq!(
        selection(&session),
        BTreeSet::from([GraphElementId::Node(machine.id)])
    );

    // Asking for what is already shown is no failure.
    assert!(
        session
            .graphs_mut()
            .reveal_graph_node(&graph, &machine.id.to_string())
            .is_success()
    );
    let revealed = session
        .graphs_mut()
        .reveal_graph_node(&graph, &step.id.to_string());
    assert!(revealed.is_success(), "{}", revealed.message);
    assert_eq!(region(&session), vec![machine.id, inner.id]);
}

#[test]
fn revealing_a_node_of_another_graph_opens_that_graph() {
    let (_temp, mut session) = created();
    let (machine, inner, step) = nested(&mut session);
    let first = document(&session).id;
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: TEMPLATE,
    });
    assert!(created.is_success(), "{}", created.message);
    assert_ne!(document(&session).id, first);

    let revealed = session
        .graphs_mut()
        .reveal_graph_node(&first.to_string(), &step.id.to_string());

    assert!(revealed.is_success(), "{}", revealed.message);
    assert_eq!(document(&session).id, first);
    assert_eq!(region(&session), vec![machine.id, inner.id]);
    assert_eq!(
        selection(&session),
        BTreeSet::from([GraphElementId::Node(step.id)])
    );
}

#[test]
fn what_no_graph_holds_cannot_be_revealed_and_the_view_stays() {
    let (_temp, mut session) = created();
    let (machine, _, step) = nested(&mut session);
    let graph = document(&session).id;
    enter(&mut session, &machine);

    let no_document = session.graphs_mut().reveal_graph_node(
        &acacia_graph::GraphId::new().to_string(),
        &step.id.to_string(),
    );
    assert!(!no_document.is_success());
    assert_eq!(document(&session).id, graph);

    let no_node = session
        .graphs_mut()
        .reveal_graph_node(&graph.to_string(), &NodeId::new().to_string());
    assert!(!no_node.is_success());
    assert_eq!(region(&session), vec![machine.id]);

    assert!(
        !session
            .graphs_mut()
            .reveal_graph_node("not an id", "nor this")
            .is_success()
    );
    assert_eq!(region(&session), vec![machine.id]);
}

#[test]
fn a_document_can_be_read_by_its_id_without_opening_it() {
    let (_temp, mut session) = created();
    let (_, _, step) = nested(&mut session);
    let first = document(&session);
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: TEMPLATE,
    });
    assert!(created.is_success(), "{}", created.message);
    let open = document(&session).id;

    let (asset, found) = session
        .graphs()
        .find_graph_document(&first.id.to_string())
        .unwrap()
        .expect("the project holds this document");

    assert_eq!(found, first);
    assert!(found.node(step.id).is_some());
    assert_eq!(document(&session).id, open, "the open Graph stays open");
    assert!(session.graphs_mut().open_graph_asset(&asset).is_success());
    assert_eq!(document(&session).id, first.id);

    assert_eq!(
        session
            .graphs()
            .find_graph_document(&acacia_graph::GraphId::new().to_string())
            .unwrap(),
        None
    );
    assert!(session.graphs().find_graph_document("not an id").is_err());
}
