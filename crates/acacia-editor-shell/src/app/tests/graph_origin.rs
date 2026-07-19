//! Graph projection-origin pan compensation. The projection origin is
//! `GRAPH_MARGIN - graph_bounds.min`, so any bounds-changing edit shifts the
//! origin and therefore every element rect. `reconcile_graph_origin_shift`
//! slides the session pan by the opposite amount and persists it through the
//! session viewport so the on-screen view never jumps after the commit lands.
//! These tests drive the reconcile against a live service (no `MainWindow`
//! harness exists in this crate) and read the projection + service view state
//! directly. Re-homed from the pre-V1 feature branch tip (645c046f).

use super::*;

/// Build a live service with an open two-node graph at known positions and return the
/// node ids. `anchor` sits at `anchor_pos` (the bounds-defining top-left corner);
/// moving it further left/up forces a projection-origin shift. `filename` keys the
/// asset path so two fixtures used in one test carry distinct (v4-random) asset ids.
fn open_graph_pan_fixture(
    filename: &str,
    anchor_pos: [f32; 2],
    other_pos: [f32; 2],
) -> (
    EditorService,
    tempfile::TempDir,
    acacia_graph::NodeId,
    acacia_graph::NodeId,
) {
    use acacia_graph::{
        descriptor, GraphDocument, GraphId, GraphNode, GraphSourceDocument, NodeId,
    };

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut service, _project) = EditorService::create_project(&project_dir, None).unwrap();
    let rel = format!("assets/graphs/{filename}.acaciadata");
    let source_file = project_dir.join(&rel);
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let anchor = NodeId::new();
    let other = NodeId::new();
    let node = |id, position| GraphNode {
        id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position,
        authored_size: Some([200.0, 120.0]),
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node(anchor, anchor_pos));
    document.nodes.push(node(other, other_pos));
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .expect("the graph source must register as an asset")
        .id
        .clone();
    service.select_asset(&asset_id);
    assert!(
        service.graph_snapshot().is_some(),
        "selecting the graph asset must open a session"
    );
    (service, temp, anchor, other)
}

/// The projection origin the current snapshot would use (matches the value the real
/// sync feeds `reconcile_graph_origin_shift`).
fn graph_projection_origin(service: &EditorService) -> [f32; 2] {
    let snapshot = service.graph_snapshot().unwrap();
    super::super::graph_surface::project_graph_snapshot(&snapshot)
        .unwrap()
        .origin
}

/// The surface-space rect of `node` in the current projection.
fn graph_node_rect(service: &EditorService, node: acacia_graph::NodeId) -> (f32, f32) {
    let snapshot = service.graph_snapshot().unwrap();
    let projection = super::super::graph_surface::project_graph_snapshot(&snapshot).unwrap();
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

    let (mut service, _temp, anchor, reference) =
        open_graph_pan_fixture("shift", [100.0, 100.0], [400.0, 300.0]);
    let zoom = 1.5_f32;
    service.set_graph_viewport([64.0, -48.0], zoom);

    // Baseline sync: seed the stored origin for this document; the first sync of a
    // document never compensates.
    let origin_before = graph_projection_origin(&service);
    let snapshot_before = service.graph_snapshot().unwrap();
    let pan_seed = super::super::graph_surface::reconcile_graph_origin_shift(
        &mut service,
        &snapshot_before,
        origin_before,
    );
    assert_eq!(
        pan_seed,
        [64.0, -48.0],
        "the first sync must not compensate"
    );

    // The reference node's on-screen position under the seeded view.
    let (ref_x0, ref_y0) = graph_node_rect(&service, reference);
    let screen0 = [pan_seed[0] + ref_x0 * zoom, pan_seed[1] + ref_y0 * zoom];

    // Move the bounds-defining node further left/up: bounds.min shrinks, so the origin
    // (GRAPH_MARGIN - bounds.min) grows.
    let mut positions = BTreeMap::new();
    positions.insert(anchor, [40.0, 30.0]);
    let (result, _) = service.move_graph_nodes("Move anchor node", positions);
    assert_eq!(
        result.status,
        acacia_editor::service::EditorCommandStatus::Succeeded
    );

    let origin_after = graph_projection_origin(&service);
    let delta = [
        origin_after[0] - origin_before[0],
        origin_after[1] - origin_before[1],
    ];
    assert!(
        delta[0] > 0.0 && delta[1] > 0.0,
        "moving the bounds-defining node left/up must grow the origin (delta {delta:?})"
    );

    let snapshot_after = service.graph_snapshot().unwrap();
    let pan_after = super::super::graph_surface::reconcile_graph_origin_shift(
        &mut service,
        &snapshot_after,
        origin_after,
    );

    // (b) the session pan shifted by exactly -Δorigin * zoom ...
    assert!((pan_after[0] - (pan_seed[0] - delta[0] * zoom)).abs() < 1e-3);
    assert!((pan_after[1] - (pan_seed[1] - delta[1] * zoom)).abs() < 1e-3);
    // ... and it was persisted into the session, not merely returned to the caller.
    let persisted = service.graph_snapshot().unwrap().view.pan;
    assert!((persisted[0] - pan_after[0]).abs() < 1e-3);
    assert!((persisted[1] - pan_after[1]).abs() < 1e-3);

    // (a) the reference node's on-screen position is unchanged within f32 epsilon.
    let (ref_x1, ref_y1) = graph_node_rect(&service, reference);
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

    let (mut service, _temp, anchor, _reference) =
        open_graph_pan_fixture("idem", [100.0, 100.0], [400.0, 300.0]);
    service.set_graph_viewport([10.0, 20.0], 1.0);

    // Seed the origin.
    let origin0 = graph_projection_origin(&service);
    let snapshot0 = service.graph_snapshot().unwrap();
    super::super::graph_surface::reconcile_graph_origin_shift(&mut service, &snapshot0, origin0);

    // Shift the origin and let the first post-edit sync compensate.
    let mut positions = BTreeMap::new();
    positions.insert(anchor, [20.0, 10.0]);
    service.move_graph_nodes("Move anchor node", positions);
    let origin1 = graph_projection_origin(&service);
    let snapshot1 = service.graph_snapshot().unwrap();
    let pan1 = super::super::graph_surface::reconcile_graph_origin_shift(
        &mut service,
        &snapshot1,
        origin1,
    );

    // A subsequent sync with no model change: same origin, so no further compensation.
    let origin2 = graph_projection_origin(&service);
    assert_eq!(
        origin2, origin1,
        "an unchanged model must not shift the origin"
    );
    let snapshot2 = service.graph_snapshot().unwrap();
    let pan2 = super::super::graph_surface::reconcile_graph_origin_shift(
        &mut service,
        &snapshot2,
        origin2,
    );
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
    let (mut service_a, _temp_a, _anchor_a, _ref_a) =
        open_graph_pan_fixture("doc-a", [100.0, 100.0], [400.0, 300.0]);
    // Document B's bounds min is far from A's, so the two documents' origins differ.
    let (mut service_b, _temp_b, _anchor_b, _ref_b) =
        open_graph_pan_fixture("doc-b", [900.0, 800.0], [1200.0, 1000.0]);

    service_a.set_graph_viewport([5.0, 5.0], 1.0);
    let origin_a = graph_projection_origin(&service_a);
    let snapshot_a = service_a.graph_snapshot().unwrap();
    super::super::graph_surface::reconcile_graph_origin_shift(
        &mut service_a,
        &snapshot_a,
        origin_a,
    );

    // Now sync document B. Its asset id differs from A's, so the reconcile must take the
    // re-seed branch and leave B's pan exactly as it went in.
    service_b.set_graph_viewport([70.0, -30.0], 1.0);
    let origin_b = graph_projection_origin(&service_b);
    let snapshot_b = service_b.graph_snapshot().unwrap();
    assert_ne!(
        snapshot_a.asset_id, snapshot_b.asset_id,
        "the two documents must have distinct asset ids"
    );
    assert_ne!(
        origin_a, origin_b,
        "the two documents must have distinct origins for a meaningful guard"
    );
    let pan_b = super::super::graph_surface::reconcile_graph_origin_shift(
        &mut service_b,
        &snapshot_b,
        origin_b,
    );
    assert_eq!(
        pan_b,
        [70.0, -30.0],
        "a document switch must not compensate the new document's pan"
    );
    assert_eq!(
        service_b.graph_snapshot().unwrap().view.pan,
        [70.0, -30.0],
        "the switched-to document's session pan must be untouched"
    );
}

/// PARITY: the graph panel's native node-body layout constants (the
/// `GraphMetrics` global in ui/panels/graph.slint) must equal the Rust
/// projection's `NODE_HEADER_HEIGHT` / `PROPERTY_ROW_HEIGHT` in
/// graph_projection.rs. The native header strip and the property rows lay out
/// against exactly the surface geometry the projection reserves for them (the
/// row y-coordinates already assume those pixel heights), so any drift between
/// the two sides would misalign every native node body under the
/// render-disabled fallback. Both sides are scanned from source and compared,
/// so bumping one constant without the other trips here.
#[test]
fn graph_layout_constants_mirror_the_rust_projection_consts() {
    let rust_src = include_str!("../../graph_projection.rs");
    let slint_src = include_str!("../../../ui/panels/graph.slint");

    // `const NAME: f32 = <n>;` -> <n>.
    fn rust_const_px(src: &str, name: &str) -> f32 {
        let marker = format!("const {name}: f32 = ");
        let start = src
            .find(&marker)
            .unwrap_or_else(|| panic!("graph_projection.rs is missing `{marker}`"))
            + marker.len();
        let rest = &src[start..];
        let end = rest
            .find(';')
            .unwrap_or_else(|| panic!("`{name}` const is not terminated"));
        rest[..end]
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("`{name}` is not a plain f32 literal"))
    }

    // `<name>: <n>px;` in the GraphMetrics global -> <n>. The `<name>: ` colon
    // form only appears on the definition; every consumer reads it as
    // `GraphMetrics.<name> * ...` with no trailing colon, so the first hit is
    // the global's value.
    fn slint_metric_px(src: &str, name: &str) -> f32 {
        let marker = format!("{name}: ");
        let start = src
            .find(&marker)
            .unwrap_or_else(|| panic!("graph.slint GraphMetrics is missing `{marker}`"))
            + marker.len();
        let rest = &src[start..];
        let end = rest
            .find("px;")
            .unwrap_or_else(|| panic!("`{name}` metric is not a plain `<n>px;` length"));
        rest[..end]
            .trim()
            .parse::<f32>()
            .unwrap_or_else(|_| panic!("`{name}` metric is not a plain px literal"))
    }

    assert_eq!(
        slint_metric_px(slint_src, "node-header-height"),
        rust_const_px(rust_src, "NODE_HEADER_HEIGHT"),
        "GraphMetrics.node-header-height must mirror NODE_HEADER_HEIGHT"
    );
    assert_eq!(
        slint_metric_px(slint_src, "property-row-height"),
        rust_const_px(rust_src, "PROPERTY_ROW_HEIGHT"),
        "GraphMetrics.property-row-height must mirror PROPERTY_ROW_HEIGHT"
    );
}
