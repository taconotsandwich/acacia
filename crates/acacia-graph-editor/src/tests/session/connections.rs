use super::*;
use crate::session::GraphEditing;

struct GraphEdgeFixture {
    _temp: tempfile::TempDir,
    service: EditorSession,
    node_b: NodeId,
    port_b_in: PortId,
    port_b_out: PortId,
    edge_a_b: EdgeId,
    edge_b_c: EdgeId,
    edge_a_c: EdgeId,
}

/// Three test-domain nodes wired A->B, B->C and A->C, so a node/port
/// disconnect has both incident edges to remove AND a non-incident edge that
/// must survive:
///
///   A.out1 --e_ab--> B.in
///   B.out  --e_bc--> C.in1
///   A.out2 --e_ac--> C.in2   (never touches B)
fn graph_edges_fixture() -> GraphEdgeFixture {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let source_file = project_dir.join("assets/graphs/edges.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let make_port = |direction: PortDirection, order: i32| GraphPort {
        id: PortId::new(),
        definition: descriptor("test.editor.port").unwrap(),
        direction,
        data_type: descriptor("test.editor.type").unwrap(),
        capacity: PortCapacity::Multi,
        default_value: None,
        order,
        extensions: Default::default(),
    };
    let make_node = |position: [f32; 2], ports: Vec<GraphPort>| GraphNode {
        id: NodeId::new(),
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position,
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports,
        extensions: Default::default(),
    };
    let make_edge = |from_node: NodeId, from_port: PortId, to_node: NodeId, to_port: PortId| GraphEdge {
        id: EdgeId::new(),
        kind: descriptor("test.editor.edge").unwrap(),
        from: GraphEndpoint {
            node: from_node,
            port: Some(from_port),
        },
        to: GraphEndpoint {
            node: to_node,
            port: Some(to_port),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };

    let a_out1 = make_port(PortDirection::Output, 0);
    let a_out2 = make_port(PortDirection::Output, 1);
    let b_in = make_port(PortDirection::Input, 0);
    let b_out = make_port(PortDirection::Output, 1);
    let c_in1 = make_port(PortDirection::Input, 0);
    let c_in2 = make_port(PortDirection::Input, 1);

    let port_a_out1 = a_out1.id;
    let port_a_out2 = a_out2.id;
    let port_b_in = b_in.id;
    let port_b_out = b_out.id;
    let port_c_in1 = c_in1.id;
    let port_c_in2 = c_in2.id;

    let node_a = make_node([0.0, 0.0], vec![a_out1, a_out2]);
    let node_b = make_node([200.0, 0.0], vec![b_in, b_out]);
    let node_c = make_node([400.0, 0.0], vec![c_in1, c_in2]);
    let id_a = node_a.id;
    let id_b = node_b.id;
    let id_c = node_c.id;

    let edge_a_b = make_edge(id_a, port_a_out1, id_b, port_b_in);
    let edge_b_c = make_edge(id_b, port_b_out, id_c, port_c_in1);
    let edge_a_c = make_edge(id_a, port_a_out2, id_c, port_c_in2);
    let id_edge_a_b = edge_a_b.id;
    let id_edge_b_c = edge_b_c.id;
    let id_edge_a_c = edge_a_c.id;

    let mut document = GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes = vec![node_a, node_b, node_c];
    document.edges = vec![edge_a_b, edge_b_c, edge_a_c];

    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    let refreshed = service.refresh_assets();
    assert_eq!(refreshed.status, EditorCommandStatus::Succeeded);
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/edges.acaciadata")
        .unwrap()
        .id
        .clone();
    let selected = service.select_asset(&asset_id);
    assert_eq!(selected.status, EditorCommandStatus::Succeeded);
    assert_eq!(service.graphs().graph_snapshot().unwrap().document.edges.len(), 3);

    GraphEdgeFixture {
        _temp: temp,
        service,
        node_b: id_b,
        port_b_in,
        port_b_out,
        edge_a_b: id_edge_a_b,
        edge_b_c: id_edge_b_c,
        edge_a_c: id_edge_a_c,
    }
}

#[test]
fn disconnect_graph_node_edges_removes_only_incident_edges_in_one_transaction() {
    let mut fixture = graph_edges_fixture();

    let (result, outcome) = fixture
        .service
        .graphs_mut()
        .disconnect_graph_node_edges(&fixture.node_b.to_string());
    assert_eq!(result.status, EditorCommandStatus::Succeeded, "{}", result.message);
    assert!(outcome.is_some());

    // Both edges touching B are gone; the A->C edge that never touched B
    // survives, order-preserving.
    let snapshot = fixture.service.graphs().graph_snapshot().unwrap();
    let remaining: Vec<_> = snapshot.document.edges.iter().map(|edge| edge.id).collect();
    assert_eq!(remaining, vec![fixture.edge_a_c]);

    // Single transaction: ONE undo restores BOTH removed edges at once (two
    // transactions would restore only one), proving the whole fan committed
    // together.
    let undone = fixture.service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    let restored = fixture.service.graphs().graph_snapshot().unwrap();
    let mut ids: Vec<_> = restored.document.edges.iter().map(|edge| edge.id).collect();
    ids.sort();
    let mut expected = vec![fixture.edge_a_b, fixture.edge_b_c, fixture.edge_a_c];
    expected.sort();
    assert_eq!(ids, expected);
}

#[test]
fn disconnect_graph_port_edges_removes_only_that_ports_edges() {
    let mut fixture = graph_edges_fixture();

    // Disconnecting B.in removes only e_ab; B.out's edge and A->C are left
    // untouched.
    let (result, outcome) = fixture
        .service
        .graphs_mut()
        .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
    assert_eq!(result.status, EditorCommandStatus::Succeeded, "{}", result.message);
    assert!(outcome.is_some());

    let snapshot = fixture.service.graphs().graph_snapshot().unwrap();
    let mut remaining: Vec<_> = snapshot.document.edges.iter().map(|edge| edge.id).collect();
    remaining.sort();
    let mut expected = vec![fixture.edge_b_c, fixture.edge_a_c];
    expected.sort();
    assert_eq!(remaining, expected);

    // Disconnecting the sibling output port removes only its own edge.
    let (result, _) = fixture
        .service
        .graphs_mut()
        .disconnect_graph_port_edges(&fixture.port_b_out.to_string());
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let after = fixture.service.graphs().graph_snapshot().unwrap();
    let remaining: Vec<_> = after.document.edges.iter().map(|edge| edge.id).collect();
    assert_eq!(remaining, vec![fixture.edge_a_c]);

    // Each disconnect was its own transaction; one undo restores the last.
    let undone = fixture.service.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    let restored = fixture.service.graphs().graph_snapshot().unwrap();
    let mut ids: Vec<_> = restored.document.edges.iter().map(|edge| edge.id).collect();
    ids.sort();
    let mut expected = vec![fixture.edge_b_c, fixture.edge_a_c];
    expected.sort();
    assert_eq!(ids, expected);
}

#[test]
fn disconnect_graph_port_with_no_edges_is_a_noop_and_bad_ids_fail() {
    let mut fixture = graph_edges_fixture();

    // A syntactically invalid id is a validation failure, mirroring
    // disconnect_graph_edge.
    let (bad, outcome) = fixture.service.graphs_mut().disconnect_graph_node_edges("not-a-uuid");
    assert_eq!(bad.status, EditorCommandStatus::Failed);
    assert!(outcome.is_none());

    // A well-formed but unknown node id fails rather than silently no-ops.
    let (missing, _) = fixture
        .service
        .graphs_mut()
        .disconnect_graph_node_edges(&NodeId::new().to_string());
    assert_eq!(missing.status, EditorCommandStatus::Failed);

    // A real port that happens to carry no edges is a clean no-op, leaving
    // every edge in place.
    fixture
        .service
        .graphs_mut()
        .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
    let (noop, outcome) = fixture
        .service
        .graphs_mut()
        .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
    assert_eq!(noop.status, EditorCommandStatus::NoOp);
    assert!(outcome.is_none());
}

#[test]
fn connecting_input_port_then_output_port_creates_directed_edge() {
    let mut fixture = graph_edges_fixture();
    let (node_a, a_out1) = {
        let doc = &fixture.service.graphs().graph_snapshot().unwrap().document;
        (doc.nodes[0].id, doc.nodes[0].ports[0].id.to_string())
    };
    let (disconnect, _) = fixture
        .service
        .graphs_mut()
        .disconnect_graph_port_edges(&fixture.port_b_in.to_string());
    assert!(disconnect.is_success(), "{disconnect:?}");
    let (connect, _) = fixture
        .service
        .graphs_mut()
        .connect_graph_ports(&fixture.port_b_in.to_string(), &a_out1);
    assert!(connect.is_success(), "{connect:?}");
    let edges = &fixture.service.graphs().graph_snapshot().unwrap().document.edges;
    assert!(
        edges
            .iter()
            .any(|edge| edge.from.node == node_a && edge.to.node == fixture.node_b)
    );
}
