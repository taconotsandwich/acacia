//! Graph projection-origin pan compensation. The projection origin is
//! `GRAPH_MARGIN - graph_bounds.min`, so any bounds-changing edit shifts the
//! origin and therefore every element rect. `reconcile_graph_origin_shift`
//! slides the session pan by the opposite amount and persists it through the
//! session viewport so the on-screen view never jumps after the commit lands.
//! These tests drive the reconcile against a live session (no `MainWindow`
//! harness exists in this crate) and read the projection + session view state
//! directly.

use crate::graph_surface::{GraphSurfaceState, project_graph_snapshot, reconcile_graph_origin_shift};
use crate::session::GraphEditing;
use acacia_editor::session::EditorSession;

use super::fixture::open_graph_pan_fixture;

/// The projection origin the current snapshot would use (matches the value the real
/// sync feeds `reconcile_graph_origin_shift`).
fn graph_projection_origin(session: &EditorSession) -> [f32; 2] {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    project_graph_snapshot(&snapshot).unwrap().origin
}

/// The surface-space rect of `node` in the current projection.
fn graph_node_rect(session: &EditorSession, node: acacia_graph::NodeId) -> (f32, f32) {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    let projection = project_graph_snapshot(&snapshot).unwrap();
    let rect = projection
        .nodes
        .into_iter()
        .find(|projected| projected.id == node)
        .expect("the reference node must project")
        .rect;
    (rect.x, rect.y)
}

/// Moving the bounds-defining node shifts the origin, and the compensation both keeps
/// the reference (non-moved) node fixed on screen and slides the session pan by exactly
/// `-Δorigin * zoom`.
#[test]
fn graph_origin_shift_compensation_keeps_reference_node_fixed_and_shifts_pan() {
    use std::collections::BTreeMap;

    let (mut session, _temp, anchor, reference) = open_graph_pan_fixture("shift", [100.0, 100.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    let zoom = 1.5_f32;
    session.graphs_mut().set_graph_viewport([64.0, -48.0], zoom);

    // Baseline sync: seed the stored origin for this document; the first sync of a
    // document never compensates.
    let origin_before = graph_projection_origin(&session);
    let snapshot_before = session.graphs().graph_snapshot().unwrap();
    let pan_seed = reconcile_graph_origin_shift(&surface, &mut session, &snapshot_before, origin_before);
    assert_eq!(pan_seed, [64.0, -48.0], "the first sync must not compensate");

    // The reference node's on-screen position under the seeded view.
    let (ref_x0, ref_y0) = graph_node_rect(&session, reference);
    let screen0 = [pan_seed[0] + ref_x0 * zoom, pan_seed[1] + ref_y0 * zoom];

    // Move the bounds-defining node further left/up: bounds.min shrinks, so the origin
    // (GRAPH_MARGIN - bounds.min) grows.
    let mut positions = BTreeMap::new();
    positions.insert(anchor, [40.0, 30.0]);
    let (result, _) = session.graphs_mut().move_graph_nodes("Move anchor node", positions);
    assert_eq!(result.status, acacia_editor::session::EditorCommandStatus::Succeeded);

    let origin_after = graph_projection_origin(&session);
    let delta = [origin_after[0] - origin_before[0], origin_after[1] - origin_before[1]];
    assert!(
        delta[0] > 0.0 && delta[1] > 0.0,
        "moving the bounds-defining node left/up must grow the origin (delta {delta:?})"
    );

    let snapshot_after = session.graphs().graph_snapshot().unwrap();
    let pan_after = reconcile_graph_origin_shift(&surface, &mut session, &snapshot_after, origin_after);

    // (b) the session pan shifted by exactly -Δorigin * zoom ...
    assert!((pan_after[0] - (pan_seed[0] - delta[0] * zoom)).abs() < 1e-3);
    assert!((pan_after[1] - (pan_seed[1] - delta[1] * zoom)).abs() < 1e-3);
    // ... and it was persisted into the session, not merely returned to the caller.
    let persisted = session.graphs().graph_snapshot().unwrap().view.pan;
    assert!((persisted[0] - pan_after[0]).abs() < 1e-3);
    assert!((persisted[1] - pan_after[1]).abs() < 1e-3);

    // (a) the reference node's on-screen position is unchanged within f32 epsilon.
    let (ref_x1, ref_y1) = graph_node_rect(&session, reference);
    let screen1 = [pan_after[0] + ref_x1 * zoom, pan_after[1] + ref_y1 * zoom];
    assert!(
        (screen1[0] - screen0[0]).abs() < 1e-3,
        "reference node jumped horizontally: {screen0:?} -> {screen1:?}"
    );
    assert!(
        (screen1[1] - screen0[1]).abs() < 1e-3,
        "reference node jumped vertically: {screen0:?} -> {screen1:?}"
    );
}

/// A second sync with no model change sees a zero origin delta and must not move the
/// pan again -- the compensation is applied once, on the sync that observes the shift.
#[test]
fn graph_origin_shift_compensation_is_idempotent_without_a_model_change() {
    use std::collections::BTreeMap;

    let (mut session, _temp, anchor, _reference) = open_graph_pan_fixture("idem", [100.0, 100.0], [400.0, 300.0]);
    let surface = GraphSurfaceState::new();
    session.graphs_mut().set_graph_viewport([10.0, 20.0], 1.0);

    // Seed the origin.
    let origin0 = graph_projection_origin(&session);
    let snapshot0 = session.graphs().graph_snapshot().unwrap();
    reconcile_graph_origin_shift(&surface, &mut session, &snapshot0, origin0);

    // Shift the origin and let the first post-edit sync compensate.
    let mut positions = BTreeMap::new();
    positions.insert(anchor, [20.0, 10.0]);
    session.graphs_mut().move_graph_nodes("Move anchor node", positions);
    let origin1 = graph_projection_origin(&session);
    let snapshot1 = session.graphs().graph_snapshot().unwrap();
    let pan1 = reconcile_graph_origin_shift(&surface, &mut session, &snapshot1, origin1);

    // A subsequent sync with no model change: same origin, so no further compensation.
    let origin2 = graph_projection_origin(&session);
    assert_eq!(origin2, origin1, "an unchanged model must not shift the origin");
    let snapshot2 = session.graphs().graph_snapshot().unwrap();
    let pan2 = reconcile_graph_origin_shift(&surface, &mut session, &snapshot2, origin2);
    assert!(
        (pan2[0] - pan1[0]).abs() < 1e-4 && (pan2[1] - pan1[1]).abs() < 1e-4,
        "an unchanged sync must leave the pan fixed ({pan1:?} then {pan2:?})"
    );
}

/// Switching to a different document must never compensate the new document's pan
/// against the previous document's origin: the guard keys the stored origin by asset
/// id, so a switch re-seeds without a bogus delta.
#[test]
fn graph_origin_shift_compensation_does_not_leak_across_a_document_switch() {
    let surface = GraphSurfaceState::new();
    let (mut session_a, _temp_a, _anchor_a, _ref_a) = open_graph_pan_fixture("doc-a", [100.0, 100.0], [400.0, 300.0]);
    // Document B's bounds min is far from A's, so the two documents' origins differ.
    let (mut session_b, _temp_b, _anchor_b, _ref_b) = open_graph_pan_fixture("doc-b", [900.0, 800.0], [1200.0, 1000.0]);

    session_a.graphs_mut().set_graph_viewport([5.0, 5.0], 1.0);
    let origin_a = graph_projection_origin(&session_a);
    let snapshot_a = session_a.graphs().graph_snapshot().unwrap();
    reconcile_graph_origin_shift(&surface, &mut session_a, &snapshot_a, origin_a);

    // Now sync document B. Its asset id differs from A's, so the reconcile must take the
    // re-seed branch and leave B's pan exactly as it went in.
    session_b.graphs_mut().set_graph_viewport([70.0, -30.0], 1.0);
    let origin_b = graph_projection_origin(&session_b);
    let snapshot_b = session_b.graphs().graph_snapshot().unwrap();
    assert_ne!(
        snapshot_a.asset_id, snapshot_b.asset_id,
        "the two documents must have distinct asset ids"
    );
    assert_ne!(
        origin_a, origin_b,
        "the two documents must have distinct origins for a meaningful guard"
    );
    let pan_b = reconcile_graph_origin_shift(&surface, &mut session_b, &snapshot_b, origin_b);
    assert_eq!(
        pan_b,
        [70.0, -30.0],
        "a document switch must not compensate the new document's pan"
    );
    assert_eq!(
        session_b.graphs().graph_snapshot().unwrap().view.pan,
        [70.0, -30.0],
        "the switched-to document's session pan must be untouched"
    );
}

#[test]
fn graph_panel_prepares_content_and_clears_geometry_without_losing_view_preferences() {
    let (mut session, _temp, _, _) = open_graph_pan_fixture("panel-view", [0.0, 0.0], [240.0, 160.0]);
    let surface = GraphSurfaceState::new();
    surface.set_snap_enabled(false);
    surface.set_minimap_visible(false);
    let panel = surface.project_session(&mut session).unwrap().unwrap();
    assert_eq!(panel.name, "panel-view.acaciadata");
    assert!(panel.content.width > 0.0);
    assert!(panel.content.height > 0.0);
    assert_eq!(surface.selectable_elements().len(), 2);
    let before = session.graphs().graph_snapshot().unwrap().view;
    let desired = [37.0, 29.0];
    assert_eq!(
        surface
            .drag_snap(&panel.projection.nodes[0].id.to_string(), desired)
            .position,
        desired
    );
    let again = surface.project_session(&mut session).unwrap().unwrap();
    assert_eq!(again.pan, before.pan);
    session.clear_selection();
    assert!(surface.project_session(&mut session).unwrap().is_none());
    assert!(surface.selectable_elements().is_empty());
    assert!(surface.ranked_create_options("").is_empty());
    assert!(!surface.view().snap_enabled);
    assert!(!surface.view().minimap_visible);
}

#[test]
fn port_gesture_connects_cancels_and_rejects_missing_ports() {
    let (mut session, _temp, _, _) = open_graph_pan_fixture("ports", [0.0, 0.0], [240.0, 160.0]);
    let surface = GraphSurfaceState::new();
    surface.project_session(&mut session).unwrap();
    let graph = session.graphs().graph_snapshot().unwrap().document;
    let output = graph.nodes[0].ports[1].id.to_string();
    let input = graph.nodes[1].ports[0].id.to_string();
    assert!(surface.select_port(&mut session, &output).is_success());
    surface.project_session(&mut session).unwrap();
    assert_eq!(surface.view().pending_port, output);
    assert!(!surface.select_port(&mut session, "missing").is_success());
    assert_eq!(surface.view().pending_port, output);
    assert!(surface.select_port(&mut session, &output).is_success());
    assert!(surface.view().pending_port.is_empty());
    assert!(session.graphs().graph_snapshot().unwrap().document.edges.is_empty());
    assert!(surface.select_port(&mut session, &output).is_success());
    let result = surface.select_port(&mut session, &input);
    assert!(result.is_success(), "{result:?}");
    assert!(surface.view().pending_port.is_empty());
    assert_eq!(session.graphs().graph_snapshot().unwrap().document.edges.len(), 1);
    let result = surface.select_port(&mut session, &input);
    assert!(result.is_success(), "{result:?}");
    session.clear_selection();
    surface.project_session(&mut session).unwrap();
    assert!(surface.view().pending_port.is_empty());
}

#[test]
fn paste_at_maps_surface_point_by_subtracting_projection_origin() {
    let (mut session, _temp, _, _) = open_graph_pan_fixture("paste", [100.0, 100.0], [500.0, 400.0]);
    let surface = GraphSurfaceState::new();
    surface.project_session(&mut session).unwrap();
    let origin = surface.origin();
    assert_ne!(origin, [0.0, 0.0]);
    let first_id = session.graphs().graph_snapshot().unwrap().document.nodes[0].id;
    assert!(
        session
            .graphs_mut()
            .select_graph_elements(vec![acacia_graph::GraphElementId::Node(first_id)], false)
            .is_success()
    );
    assert!(session.graphs_mut().copy_graph_selection().is_success());
    let pasted = surface.paste_at(&mut session, [200.0, 300.0]);
    assert!(pasted.is_success(), "{pasted:?}");
    let nodes = &session.graphs().graph_snapshot().unwrap().document.nodes;
    assert_eq!(nodes.len(), 3);
    assert!(
        nodes.iter().any(|n| {
            (n.position[0] - (200.0 - origin[0])).abs() < 1.0 && (n.position[1] - (300.0 - origin[1])).abs() < 1.0
        }),
        "nodes={nodes:?}, origin={origin:?}"
    );
}
