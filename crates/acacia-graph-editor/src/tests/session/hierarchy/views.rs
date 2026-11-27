use super::*;

#[test]
fn each_region_keeps_its_view_through_a_structural_undo() {
    let (_temp, mut session) = created();
    let machine = created_node(&mut session, MACHINE);
    assert!(
        session
            .graphs_mut()
            .set_graph_viewport([10.0, 20.0], 1.5)
            .is_success()
    );
    let top = GraphElementId::Node(machine.id);
    session.graphs_mut().select_graph_element(Some(top), false);

    enter(&mut session, &machine);
    let fresh = session.graphs().graph_snapshot().unwrap().view;
    assert_eq!(fresh.pan, [0.0, 0.0]);
    assert_eq!(fresh.zoom, 1.0);
    assert!(fresh.selection.is_empty());

    assert!(
        session
            .graphs_mut()
            .set_graph_viewport([30.0, 40.0], 0.5)
            .is_success()
    );
    let step = created_node(&mut session, STEP);
    let _undone = created_node(&mut session, STEP);
    let inside = GraphElementId::Node(step.id);
    session
        .graphs_mut()
        .select_graph_element(Some(inside), false);
    assert!(session.undo().is_success());

    let view = session.graphs().graph_snapshot().unwrap().view;
    assert_eq!(view.region, [machine.id]);
    assert_eq!(view.pan, [30.0, 40.0]);
    assert_eq!(view.zoom, 0.5);
    assert_eq!(view.selection, BTreeSet::from([inside]));

    assert!(session.graphs_mut().leave_graph_region().is_success());
    let view = session.graphs().graph_snapshot().unwrap().view;
    assert_eq!(view.pan, [10.0, 20.0]);
    assert_eq!(view.zoom, 1.5);
    assert_eq!(view.selection, BTreeSet::from([top]));

    enter(&mut session, &machine);
    let view = session.graphs().graph_snapshot().unwrap().view;
    assert_eq!(view.pan, [30.0, 40.0]);
    assert_eq!(view.selection, BTreeSet::from([inside]));
}

#[test]
fn an_undo_that_removes_the_viewed_region_falls_back_to_an_ancestor() {
    let (_temp, mut session) = created();
    let machine = created_node(&mut session, MACHINE);
    assert!(
        session
            .graphs_mut()
            .set_graph_viewport([10.0, 20.0], 1.5)
            .is_success()
    );
    enter(&mut session, &machine);
    let inner = created_node(&mut session, INNER);
    assert!(
        session
            .graphs_mut()
            .set_graph_viewport([30.0, 40.0], 0.5)
            .is_success()
    );
    enter(&mut session, &inner);
    assert!(
        session
            .graphs_mut()
            .set_graph_viewport([50.0, 60.0], 2.0)
            .is_success()
    );

    assert!(session.undo().is_success());
    let view = session.graphs().graph_snapshot().unwrap().view;
    assert_eq!(view.region, [machine.id]);
    assert_eq!(view.pan, [30.0, 40.0]);
    assert_eq!(view.zoom, 0.5);

    assert!(session.undo().is_success());
    let view = session.graphs().graph_snapshot().unwrap().view;
    assert!(view.region.is_empty());
    assert_eq!(view.pan, [10.0, 20.0]);
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .is_empty()
    );

    assert!(session.redo().is_success());
    assert!(session.redo().is_success());
    assert!(region(&session).is_empty());
    enter(&mut session, &machine);
    enter(&mut session, &inner);
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().view.pan,
        [50.0, 60.0]
    );
}
