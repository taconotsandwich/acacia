use super::{ContextAction, GraphSurfaceState};
use crate::session::GraphEditing;
use acacia_editor::dock::controller::DockWindow;
use acacia_editor::session::EditorSession;

/// Build a live session with an open single-node graph whose node carries the
/// given properties, and return the node id. Mirrors `open_graph_pan_fixture` but
/// seeds real authored properties so the native node-body commit path can be
/// driven against them.
fn open_graph_property_fixture(
    filename: &str,
    node_props: &[(&str, acacia_graph::GraphValue)],
) -> (EditorSession, tempfile::TempDir, acacia_graph::NodeId) {
    crate::initialize_editor_registry();
    use acacia_graph::{
        GraphDocument, GraphId, GraphNode, GraphSourceDocument, NodeId, descriptor,
    };

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _project) = EditorSession::create_project(&project_dir, None).unwrap();
    let rel = format!("assets/graphs/{filename}.acaciadata");
    let source_file = project_dir.join(&rel);
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let node_id = NodeId::new();
    let mut node = GraphNode {
        id: node_id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [40.0, 40.0],
        authored_size: Some([200.0, 120.0]),
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    for (key, value) in node_props {
        node.properties
            .insert(descriptor(key).unwrap().key, value.clone());
    }
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    session.refresh_assets();
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .expect("the graph source must register as an asset")
        .id
        .clone();
    session.select_asset(&asset_id);
    assert!(
        session.graphs().graph_snapshot().is_some(),
        "selecting the graph asset must open a session"
    );
    (session, temp, node_id)
}

/// Read a node's current authored property value from the live snapshot.
fn graph_node_property(
    session: &EditorSession,
    node: acacia_graph::NodeId,
    property: &str,
) -> acacia_graph::GraphValue {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    snapshot
        .document
        .node(node)
        .expect("the fixture node must be present")
        .properties
        .get(&acacia_graph::descriptor(property).unwrap().key)
        .expect("the property must be authored")
        .clone()
}

/// The native node-body commit callback (`graph-commit-property`) routes by the
/// component sign to the two by-text setters: a negative component is a whole-value
/// edit, a non-negative component splices a single channel. Driving the extracted
/// router against a live session proves both arms land the intended transaction on
/// the intended shape -- the same router the raster html-pointer/-key branches now
/// share, so the two input worlds are one code path.
#[test]
fn graph_commit_property_routes_by_component_sign() {
    use acacia_graph::GraphValue;

    let (mut session, _temp, node) = open_graph_property_fixture(
        "commit",
        &[
            ("test.editor.scalar", GraphValue::F64(0.5)),
            ("test.editor.vec3", GraphValue::Vec3([1.0, 2.0, 3.0])),
        ],
    );
    let node = node.to_string();

    // component < 0 -> whole-value setter (set_graph_node_property_by_text).
    let result =
        super::commands::commit_property(&mut session, &node, "test.editor.scalar", -1, "0.75");
    assert!(
        result.is_success(),
        "the scalar whole-value commit must land"
    );
    assert_eq!(
        graph_node_property(&session, node.parse().unwrap(), "test.editor.scalar"),
        GraphValue::F64(0.75)
    );

    // component >= 0 -> per-channel setter (set_graph_node_property_component_by_text).
    // Only channel 1 changes; the others are supplied unchanged. If this routed to
    // the whole-value setter instead, parsing "9" as a 3-component Vec3 would fail
    // and the value would not change -- so [1, 9, 3] proves the per-channel route.
    let result = super::commands::commit_property(&mut session, &node, "test.editor.vec3", 1, "9");
    assert!(result.is_success(), "the per-channel commit must land");
    assert_eq!(
        graph_node_property(&session, node.parse().unwrap(), "test.editor.vec3"),
        GraphValue::Vec3([1.0, 9.0, 3.0])
    );
}

#[test]
fn enum_choice_keeps_its_window_and_rejects_a_revised_or_cancelled_document() {
    use acacia_graph::{GraphValue, descriptor};
    let (mut session, _temp, node) = open_graph_property_fixture(
        "enum",
        &[(
            "test.editor.mode",
            GraphValue::Enum(descriptor("test.editor.mode.linear").unwrap().key),
        )],
    );
    let state = GraphSurfaceState::new();
    let main = DockWindow::Main;
    let floating = DockWindow::Floating("graph".into());
    state.open_enum(
        &session,
        &main,
        &node.to_string(),
        "test.editor.mode",
        [4.0, 5.0],
    );
    state.open_enum(
        &session,
        &floating,
        &node.to_string(),
        "test.editor.mode",
        [8.0, 9.0],
    );
    state.close_enum(&main);
    assert!(!state.menu_view(&main).enum_open);
    assert!(state.menu_view(&floating).enum_open);
    assert!(
        state
            .choose_enum(&mut session, &main, None)
            .error_kind
            .is_some()
    );
    let before = session.graphs().graph_snapshot().unwrap().revision;
    session
        .graphs_mut()
        .move_graph_node(&node.to_string(), 120.0, 180.0);
    assert!(session.graphs().graph_snapshot().unwrap().revision > before);
    assert!(
        state
            .choose_enum(&mut session, &floating, None)
            .error_kind
            .is_some()
    );
    assert!(!state.menu_view(&floating).enum_open);
    state.open_enum(
        &session,
        &main,
        &node.to_string(),
        "test.editor.mode",
        [4.0, 5.0],
    );
    assert!(
        state
            .choose_enum(&mut session, &main, None)
            .error_kind
            .is_none()
    );
    assert!(
        state
            .choose_enum(&mut session, &main, None)
            .error_kind
            .is_some()
    );
}

#[test]
fn create_palette_captures_document_coordinates_and_owns_filter_navigation() {
    let (mut session, _temp, _node) = open_graph_property_fixture("palette", &[]);
    let state = GraphSurfaceState::new();
    state.project_session(&mut session).unwrap();
    session.graphs_mut().set_graph_viewport([30.0, 40.0], 2.0);
    state.open_create(&session, &DockWindow::Main, [150.0, 200.0]);
    state.filter_create(&DockWindow::Main, "test.editor.node");
    state.highlight_create(&DockWindow::Main, 999);
    let view = state.menu_view(&DockWindow::Main);
    assert_eq!(view.highlight, view.rows.len().saturating_sub(1));
    let origin = state.origin();
    assert!(
        state
            .create_from_palette(&mut session, &DockWindow::Main, None)
            .is_success()
    );
    let snapshot = session.graphs().graph_snapshot().unwrap();
    assert!(
        snapshot
            .document
            .nodes
            .iter()
            .any(|node| node.position == [60.0 - origin[0], 80.0 - origin[1]])
    );
    assert!(!state.menu_view(&DockWindow::Main).create_open);
    assert!(
        state
            .create_from_palette(&mut session, &DockWindow::Main, None)
            .error_kind
            .is_some()
    );
    assert!(session.undo().is_success());
    assert_eq!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .nodes
            .len(),
        1
    );
}

#[test]
fn graph_context_action_uses_the_original_hit_after_selection_changes() {
    let (mut session, _temp, node) = open_graph_property_fixture("context", &[]);
    let state = GraphSurfaceState::new();
    let panel = state.project_session(&mut session).unwrap().unwrap();
    let rect = panel.projection.nodes[0].rect;
    let (kind, _) = state.open_context(
        &mut session,
        &DockWindow::Main,
        [rect.x + rect.width / 2.0, rect.y + 10.0],
    );
    assert_eq!(kind, "node");
    session
        .graphs_mut()
        .select_graph_elements(Vec::new(), false);
    assert!(
        state
            .context_command(&mut session, &DockWindow::Main, ContextAction::Delete)
            .is_success()
    );
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .node(node)
            .is_none()
    );
    assert!(session.undo().is_success());
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .node(node)
            .is_some()
    );
}
