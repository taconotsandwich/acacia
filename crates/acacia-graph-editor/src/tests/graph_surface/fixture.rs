use crate::session::GraphEditing;
use acacia_editor::session::EditorSession;

/// Build a live session with an open two-node graph at known positions and return the
/// node ids. `anchor` sits at `anchor_pos` (the bounds-defining top-left corner);
/// moving it further left/up forces a projection-origin shift. `filename` keys the
/// asset path so two fixtures used in one test carry distinct (v4-random) asset ids.
pub(crate) fn open_graph_pan_fixture(
    filename: &str,
    anchor_pos: [f32; 2],
    other_pos: [f32; 2],
) -> (
    EditorSession,
    tempfile::TempDir,
    acacia_graph::NodeId,
    acacia_graph::NodeId,
) {
    crate::initialize_editor_registry();
    use acacia_core::{PortCapacity, PortDirection};
    use acacia_graph::{GraphDocument, GraphId, GraphNode, GraphPort, GraphSourceDocument, NodeId, PortId, descriptor};

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _project) = EditorSession::create_project(&project_dir, None).unwrap();
    let rel = format!("assets/graphs/{filename}.acaciadata");
    let source_file = project_dir.join(&rel);
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let anchor = NodeId::new();
    let other = NodeId::new();
    let node = |id, position| GraphNode {
        id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position,
        authored_size: Some([200.0, 120.0]),
        parent: None,
        order: None,
        properties: Default::default(),
        ports: [PortDirection::Input, PortDirection::Output]
            .into_iter()
            .enumerate()
            .map(|(order, direction)| GraphPort {
                id: PortId::new(),
                definition: descriptor("test.editor.port").unwrap(),
                direction,
                data_type: descriptor("test.editor.float").unwrap(),
                capacity: PortCapacity::Multi,
                default_value: None,
                order: order as i32,
                extensions: Default::default(),
            })
            .collect(),
        extensions: Default::default(),
    };
    let mut document = GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node(anchor, anchor_pos));
    document.nodes.push(node(other, other_pos));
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
    (session, temp, anchor, other)
}
