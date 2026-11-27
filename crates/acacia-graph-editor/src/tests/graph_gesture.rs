use super::*;
use crate::graph_surface::tests::fixture::open_graph_pan_fixture;
use crate::session::GraphEditing;

#[test]
fn node_motion_is_transient_cancel_preserves_source_and_release_is_one_undoable_edit() {
    let (mut session, _temp, node, _) =
        open_graph_pan_fixture("drag", [100.0, 100.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    surface.set_snap_enabled(false);
    let panel = surface.project_session(&mut session).unwrap().unwrap();
    let initial = session.graphs().graph_snapshot().unwrap();
    let mut gesture = GraphGesture::default();
    let press = GraphPress::Node(node.to_string());
    gesture.begin(&session, &surface, press.clone(), [250.0, 250.0], false);
    let preview = gesture.update(&surface, [275.0, 280.0]);
    assert_eq!(
        preview.node.unwrap().1,
        [
            100.0 + panel.projection.origin[0] + 25.0,
            100.0 + panel.projection.origin[1] + 30.0
        ]
    );
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().revision,
        initial.revision
    );
    assert!(
        gesture
            .finish(&mut session, &surface, [275.0, 280.0], true)
            .command
            .is_none()
    );
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document,
        initial.document
    );
    gesture.begin(&session, &surface, press, [250.0, 250.0], false);
    let end = gesture.finish(&mut session, &surface, [275.0, 280.0], false);
    assert!(end.command.unwrap().is_success());
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().revision,
        initial.revision + 1
    );
    assert_eq!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .iter()
            .find(|n| n.id == node)
            .unwrap()
            .position,
        [125.0, 130.0]
    );
    session.undo();
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document,
        initial.document
    );
}

#[test]
fn marquee_selects_only_on_release_and_cancel_does_not_clear_selection() {
    let (mut session, _temp, node, _) =
        open_graph_pan_fixture("marquee", [0.0, 0.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    surface.project_session(&mut session).unwrap();
    session
        .graphs_mut()
        .select_graph_element_by_id("node", &node.to_string(), false);
    let mut gesture = GraphGesture::default();
    gesture.begin(&session, &surface, GraphPress::Canvas, [0.0, 0.0], false);
    assert!(gesture.update(&surface, [3.0, 3.0]).marquee.is_none());
    assert!(gesture.update(&surface, [1000.0, 1000.0]).marquee.is_some());
    assert_eq!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .view
            .selection
            .len(),
        1
    );
    gesture.finish(&mut session, &surface, [1000.0, 1000.0], true);
    assert_eq!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .view
            .selection
            .len(),
        1
    );
    gesture.begin(
        &session,
        &surface,
        GraphPress::Canvas,
        [1000.0, 1000.0],
        false,
    );
    assert!(
        gesture
            .finish(&mut session, &surface, [0.0, 0.0], false)
            .command
            .unwrap()
            .is_success()
    );
    assert_eq!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .view
            .selection
            .len(),
        2
    );
}

#[test]
fn wire_preview_reuses_validation_and_only_a_valid_release_connects() {
    let (mut session, _temp, node, other) =
        open_graph_pan_fixture("wire", [0.0, 0.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    let panel = surface.project_session(&mut session).unwrap().unwrap();
    let from = panel
        .projection
        .ports
        .iter()
        .find(|port| port.node == node && port.direction == PortDirection::Output)
        .unwrap();
    let to = panel
        .projection
        .ports
        .iter()
        .find(|port| port.node == other && port.direction == PortDirection::Input)
        .unwrap();
    let bad = panel
        .projection
        .ports
        .iter()
        .find(|port| port.node == other && port.direction == PortDirection::Output)
        .unwrap();
    let mut gesture = GraphGesture::default();
    let press = GraphPress::Port(from.id.to_string());
    assert!(
        session
            .graphs()
            .graph_ports_can_connect(&from.id.to_string(), &to.id.to_string())
    );
    assert!(
        !session
            .graphs()
            .graph_ports_can_connect(&from.id.to_string(), &bad.id.to_string())
    );
    gesture.begin(&session, &surface, press.clone(), from.anchor, false);
    assert!(gesture.update(&surface, to.anchor).wire.is_some());
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .edges
            .is_empty()
    );
    gesture.finish(&mut session, &surface, to.anchor, true);
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .edges
            .is_empty()
    );
    gesture.begin(&session, &surface, press.clone(), from.anchor, false);
    let rejected = gesture.finish(&mut session, &surface, bad.anchor, false);
    assert_eq!(rejected.rejected_port, bad.id.to_string());
    assert!(rejected.command.is_none());
    gesture.begin(&session, &surface, press, from.anchor, false);
    assert!(
        gesture
            .finish(&mut session, &surface, to.anchor, false)
            .command
            .unwrap()
            .is_success()
    );
    assert_eq!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .edges
            .len(),
        1
    );
    session.undo();
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .edges
            .is_empty()
    );
}

#[test]
fn cancelled_pan_and_minimap_leave_view_unchanged_and_zoom_preserves_pointer_anchor() {
    let (mut session, _temp, _, _) =
        open_graph_pan_fixture("navigation", [0.0, 0.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    surface.project_session(&mut session).unwrap();
    let initial = session.graphs().graph_snapshot().unwrap().view;
    let mut gesture = GraphGesture::default();
    for press in [
        GraphPress::Pan {
            context_menu: false,
        },
        GraphPress::Center {
            viewport: [800.0, 600.0],
        },
    ] {
        gesture.begin(&session, &surface, press, [20.0, 30.0], false);
        assert!(gesture.update(&surface, [40.0, 70.0]).pan.is_some());
        gesture.finish(&mut session, &surface, [40.0, 70.0], true);
        assert_eq!(
            session.graphs().graph_snapshot().unwrap().view.pan,
            initial.pan
        );
    }
    let pointer = [123.0, 456.0];
    let before = surface_point(pointer, initial.pan, initial.zoom);
    zoom_graph_at(&mut session, 2.0, pointer).unwrap();
    let view = session.graphs().graph_snapshot().unwrap().view;
    let after = surface_point(pointer, view.pan, view.zoom);
    assert!((before[0] - after[0]).abs() < 0.001 && (before[1] - after[1]).abs() < 0.001);
}

#[test]
fn external_edit_invalidates_captured_drag_instead_of_overwriting_it() {
    let (mut session, _temp, node, other) =
        open_graph_pan_fixture("stale-drag", [0.0, 0.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    surface.project_session(&mut session).unwrap();
    let mut gesture = GraphGesture::default();
    gesture.begin(
        &session,
        &surface,
        GraphPress::Node(node.to_string()),
        [250.0, 250.0],
        false,
    );
    session
        .graphs_mut()
        .move_graph_node(&other.to_string(), 500.0, 400.0);
    let revision = session.graphs().graph_snapshot().unwrap().revision;
    assert!(
        gesture
            .finish(&mut session, &surface, [300.0, 300.0], false)
            .command
            .is_none()
    );
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().revision,
        revision
    );
}
