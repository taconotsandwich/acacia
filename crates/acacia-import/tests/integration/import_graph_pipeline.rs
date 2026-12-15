use acacia_core::{PortCapacity, PortDirection};
use acacia_graph::{
    EdgeId, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort, GraphSourceDocument, GraphValue,
    NodeId, PortId, descriptor,
};
use acacia_graph_view::{GraphViewNodeId, decode_graph_view_asset};
use acacia_shader::{SHADER_GRAPH_DOMAIN_VERSION, Shader, ShaderGraphDescriptorKeys as Keys, shader_graph_domain};

use crate::support;

fn shader_graph_source() -> GraphSourceDocument {
    let reference = |key: &str| descriptor(key).expect("static shader descriptor is valid");
    let color_port = GraphPort {
        id: PortId::new(),
        definition: reference(Keys::PORT_CONSTANT_COLOR_VALUE),
        direction: PortDirection::Output,
        data_type: reference(Keys::TYPE_COLOR),
        capacity: PortCapacity::Multi,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let mut color = GraphNode {
        id: NodeId::new(),
        kind: reference(Keys::NODE_CONSTANT_COLOR),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [40.0, 80.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: vec![color_port.clone()],
        extensions: Default::default(),
    };
    color.properties.insert(
        reference(Keys::PROPERTY_VALUE).key,
        GraphValue::Color([0.2, 0.4, 0.8, 1.0]),
    );

    let output_port = GraphPort {
        id: PortId::new(),
        definition: reference(Keys::PORT_UNLIT_COLOR),
        direction: PortDirection::Input,
        data_type: reference(Keys::TYPE_COLOR),
        capacity: PortCapacity::Single,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let output = GraphNode {
        id: NodeId::new(),
        kind: reference(Keys::NODE_OUTPUT_UNLIT),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [360.0, 80.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: vec![output_port.clone()],
        extensions: Default::default(),
    };

    let edge = GraphEdge {
        id: EdgeId::new(),
        kind: reference(Keys::EDGE_VALUE),
        from: GraphEndpoint {
            node: color.id,
            port: Some(color_port.id),
        },
        to: GraphEndpoint {
            node: output.id,
            port: Some(output_port.id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    };
    let mut graph = GraphDocument::new(GraphId::new(), shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.nodes = vec![color, output];
    graph.edges = vec![edge];
    GraphSourceDocument::from_graph(graph).expect("valid shader graph source")
}

#[test]
fn project_service_compiles_graph_source_into_runtime_shader() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let source_path = asset_dir.join("lit.acaciadata");
    let source = shader_graph_source();
    let graph_id = source.graph().id;
    let node_ids = source.graph().nodes.iter().map(|node| node.id).collect::<Vec<_>>();
    std::fs::write(&source_path, source.source_bytes()).unwrap();

    let target = acacia_asset::ImportTarget::default();
    let service = support::import_service(project.path(), target.clone(), &["acacia-graph", "acacia-rendering"]);
    let asset_id = service.import_file(&source_path).expect("Graph imports").asset_id;
    let transaction = service.begin().expect("inspect graph import");
    let entry = transaction.registry().lookup(asset_id).expect("registry entry");
    let compiled_bytes = std::fs::read(
        transaction
            .output_path(asset_id)
            .expect("resolve runtime artifact path")
            .expect("recorded runtime artifact path"),
    )
    .expect("runtime artifact");
    let shader = Shader::decode(&compiled_bytes).expect("decode Stage 2 compiled Shader");
    assert_eq!(shader.key().shader, format!("project://{asset_id}"));

    assert_eq!(entry.type_name(), "acacia.shader.shader");

    let view_entry = transaction
        .registry()
        .lookup_by_path("assets/lit.acaciadata#graph/view.acaciadata")
        .expect("baked immutable GraphView subasset");
    assert_eq!(view_entry.type_name(), "acacia.graphview.graphview");
    let view_bytes = std::fs::read(
        transaction
            .output_path(view_entry.id())
            .expect("resolve GraphView artifact path")
            .expect("recorded GraphView artifact path"),
    )
    .expect("GraphView bytes");
    let view = decode_graph_view_asset(&view_bytes).expect("GraphView cache decodes");
    assert_eq!(view.graph_id().value(), graph_id.value());
    assert_eq!(view.domain().key(), shader_graph_domain().key.as_str());
    assert_eq!(view.title(), "lit");
    assert_eq!(view.nodes().len(), node_ids.len());
    for id in node_ids {
        assert!(view.node(GraphViewNodeId::from_uuid(id.value())).is_some());
    }
    assert!(
        !view_bytes
            .windows(b"type = \"Graph\"".len())
            .any(|window| window == b"type = \"Graph\"")
    );
    drop(transaction);

    let store = acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
    let raw_wgsl = store
        .read_raw_output(&target, asset_id)
        .expect("read raw Stage 1 WGSL output")
        .expect("recorded raw Stage 1 WGSL output");
    let wgsl = String::from_utf8(raw_wgsl).expect("raw Stage 1 WGSL is UTF-8");
    assert!(wgsl.contains("fn fs_main"));
    assert!(!wgsl.contains("type = \"Graph\""));
}

#[test]
fn graph_route_remains_reserved_when_graph_package_is_disabled() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let source_path = asset_dir.join("lit.acaciadata");
    std::fs::write(&source_path, shader_graph_source().source_bytes()).unwrap();

    let service = support::import_service(
        project.path(),
        acacia_asset::ImportTarget::default(),
        &["acacia-rendering"],
    );
    let error = service
        .import_file(&source_path)
        .expect_err("missing package compiler must be explicit");

    assert!(error.to_string().contains("no Graph compiler is registered"));
    assert!(service.begin().unwrap().registry().all_entries().is_empty());
}

#[test]
fn graph_route_remains_reserved_when_domain_runtime_package_is_disabled() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let source_path = asset_dir.join("lit.acaciadata");
    std::fs::write(&source_path, shader_graph_source().source_bytes()).unwrap();

    let service = support::import_service(project.path(), acacia_asset::ImportTarget::default(), &["acacia-graph"]);
    let error = service
        .import_file(&source_path)
        .expect_err("missing domain runtime compiler must be explicit");

    assert!(error.to_string().contains("no Graph compiler is registered"));
    assert!(service.begin().unwrap().registry().all_entries().is_empty());
}
