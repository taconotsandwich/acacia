use acacia_core::{PortCapacity, PortDirection, VariableScope};
use acacia_graph::{
    EdgeId, GraphAssetValue, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphSourceDocument, GraphValue, GraphVariable, NodeId, PortId, VariableId, descriptor,
};
use acacia_render::material::{MATERIAL_INSTANCE_SCHEMA, MaterialShader, MaterialShaderRender};
use acacia_shader::{SHADER_GRAPH_DOMAIN_VERSION, ShaderGraphDescriptorKeys as Keys, shader_graph_domain};

use crate::support;

mod shader_subgraphs;
mod surface_shaders;

fn shader_graph_source() -> GraphSourceDocument {
    color_output_graph(
        GraphId::new(),
        Keys::NODE_OUTPUT_UNLIT,
        Keys::PORT_UNLIT_COLOR,
        [0.2, 0.4, 0.8, 1.0],
    )
}

/// Graph `id`: a constant `color` wired into the `port` input of a `master`
/// output node.
fn color_output_graph(id: GraphId, master: &str, port: &str, color: [f64; 4]) -> GraphSourceDocument {
    let reference = |key: &str| descriptor(key).expect("static shader descriptor is valid");
    let color_port = GraphPort {
        id: PortId::new(),
        definition: reference(Keys::PORT_OUTPUT),
        direction: PortDirection::Output,
        data_type: reference(Keys::TYPE_COLOR),
        capacity: PortCapacity::Multi,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let mut constant = GraphNode {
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
    constant
        .properties
        .insert(reference(Keys::PROPERTY_VALUE).key, GraphValue::Color(color));

    let output_port = GraphPort {
        id: PortId::new(),
        definition: reference(port),
        direction: PortDirection::Input,
        data_type: reference(Keys::TYPE_COLOR),
        capacity: PortCapacity::Single,
        default_value: None,
        order: 0,
        extensions: Default::default(),
    };
    let output = GraphNode {
        id: NodeId::new(),
        kind: reference(master),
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
            node: constant.id,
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
    let mut graph = GraphDocument::new(id, shader_graph_domain(), SHADER_GRAPH_DOMAIN_VERSION);
    graph.nodes = vec![constant, output];
    graph.edges = vec![edge];
    GraphSourceDocument::from_graph(graph).expect("valid shader graph source")
}

/// The palette's node of kind `key`.
fn palette_node(key: &str) -> GraphNode {
    acacia_shader::shader_graph_node_kinds()
        .into_iter()
        .find(|kind| kind.reference.key.as_str() == key)
        .expect("the palette offers the node")
        .instantiate([0.0, 0.0], None)
        .expect("the palette node instantiates")
}

/// An edge from port `from.1` of one node to port `to.1` of another.
fn value_edge(from: (&GraphNode, usize), to: (&GraphNode, usize)) -> GraphEdge {
    let endpoint = |(node, port): (&GraphNode, usize)| GraphEndpoint {
        node: node.id,
        port: Some(node.ports[port].id),
    };
    GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_VALUE).unwrap(),
        from: endpoint(from),
        to: endpoint(to),
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    }
}

/// An unlit graph whose output is the constant `color` times a sample of the
/// texture parameter, which defaults to `texture_id`.
fn dependent_shader_graph_source(
    graph_id: GraphId,
    texture_id: acacia_core::AssetId,
    color: [f64; 4],
) -> GraphSourceDocument {
    let mut source = color_output_graph(graph_id, Keys::NODE_OUTPUT_UNLIT, Keys::PORT_UNLIT_COLOR, color)
        .graph()
        .clone();
    let texture = VariableId::new();
    let mut parameter = GraphNode {
        kind: descriptor(Keys::NODE_PARAMETER).unwrap(),
        ..palette_node(Keys::NODE_CONSTANT_COLOR)
    };
    parameter.properties = [(
        descriptor(Keys::PROPERTY_VARIABLE).unwrap().key,
        GraphValue::Variable(texture),
    )]
    .into_iter()
    .collect();
    parameter.ports[0].definition = descriptor(Keys::PORT_OUTPUT).unwrap();
    parameter.ports[0].data_type = descriptor(Keys::TYPE_TEXTURE_2D).unwrap();
    let sample = palette_node(Keys::NODE_SAMPLE_TEXTURE_2D);
    let product = palette_node(Keys::NODE_MULTIPLY);
    source.edges = vec![
        value_edge((&parameter, 0), (&sample, 0)),
        value_edge((&source.nodes[0], 0), (&product, 0)),
        value_edge((&sample, 2), (&product, 1)),
        value_edge((&product, 2), (&source.nodes[1], 0)),
    ];
    source.nodes.extend([parameter, sample, product]);
    source.variables.push(GraphVariable {
        id: texture,
        name: "Texture".to_owned(),
        data_type: descriptor(Keys::TYPE_TEXTURE_2D).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Asset(GraphAssetValue {
            asset: texture_id,
            expected: None,
        })),
        order: 0,
        extensions: Default::default(),
    });
    source.variables.push(GraphVariable {
        id: VariableId::new(),
        name: "Tint".to_owned(),
        data_type: descriptor(Keys::TYPE_COLOR).unwrap(),
        scope: VariableScope::Input,
        default_value: Some(GraphValue::Color(color)),
        order: 1,
        extensions: Default::default(),
    });
    GraphSourceDocument::from_graph(source).expect("valid dependent shader graph source")
}

/// The material shader a graph publishes, from its baked bytes.
fn material_shader(bytes: &[u8]) -> MaterialShader {
    acacia_binary::from_value(acacia_binary::binary_value::decode(bytes).unwrap()).unwrap()
}

fn graph_outputs(
    service: &acacia_import::ProjectImportService,
    asset_id: acacia_core::AssetId,
) -> (
    acacia_asset::ImportRecord,
    std::collections::HashMap<acacia_core::AssetId, Vec<u8>>,
) {
    let transaction = service.begin().expect("inspect graph import");
    let record = transaction
        .manifest()
        .record_for_output(asset_id)
        .expect("graph import record")
        .clone();
    let bytes = record
        .outputs
        .iter()
        .map(|output| {
            let path = transaction
                .output_path(output.asset_id)
                .expect("resolve graph output")
                .expect("graph output exists");
            (output.asset_id, std::fs::read(path).expect("graph output bytes"))
        })
        .collect();
    (record, bytes)
}

#[test]
fn project_service_compiles_graph_source_into_runtime_shader() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let source_path = asset_dir.join("lit.acaciadata");
    let source = shader_graph_source();
    std::fs::write(&source_path, source.source_bytes()).unwrap();

    let target = acacia_asset::ImportTarget::default();
    let service = support::import_service(
        project.path(),
        target.clone(),
        &["acacia-graph", "acacia-rendering", "acacia-rendering3d"],
    );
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
    let shader = acacia_shader::engine::decode_shader(&compiled_bytes).expect("decode Stage 2 compiled Shader");
    assert_eq!(
        acacia_shader::engine::shader_key(&shader).shader,
        format!("project://{asset_id}")
    );

    assert_eq!(entry.type_name(), "acacia.shader.shader");
    assert!(
        transaction
            .registry()
            .lookup_by_path("assets/lit.acaciadata#graph/view.acaciadata")
            .is_none(),
        "Graph import must not publish a baked view.acaciadata subasset"
    );
    let material_entry = transaction
        .registry()
        .lookup_by_path("assets/lit.acaciadata#graph/material.acaciadata")
        .expect("published material shader subasset");
    assert_eq!(material_entry.type_name(), "acacia.material.materialshader");
    let material_id = material_entry.id();
    let material = material_shader(
        &std::fs::read(
            transaction
                .output_path(material_id)
                .expect("resolve material shader artifact path")
                .expect("recorded material shader artifact path"),
        )
        .expect("material shader bytes"),
    );
    assert_eq!(material.shader.id(), asset_id);
    assert!(
        matches!(material.render, MaterialShaderRender::Unlit { .. }),
        "{:?}",
        material.render
    );
    drop(transaction);

    let store = acacia_asset::ProjectImportStore::open(project.path()).expect("open import store");
    let raw_wgsl = store
        .read_raw_output(&target, asset_id)
        .expect("read raw Stage 1 WGSL output")
        .expect("recorded raw Stage 1 WGSL output");
    let wgsl = String::from_utf8(raw_wgsl).expect("raw Stage 1 WGSL is UTF-8");
    assert!(wgsl.contains("fn sample_unlit_surface"));
    assert!(!wgsl.contains("type = \"Graph\""));

    // The material the editor creates for a graph: an instance of the
    // material shader the graph publishes, named by its subasset key.
    let instance_path = asset_dir.join("lit_material.acaciadata");
    std::fs::write(
        &instance_path,
        format!(
            "type = \"acacia.material.materialinstance\"\nschema = {MATERIAL_INSTANCE_SCHEMA}\n\
             shader = \"project://assets/lit.acaciadata#graph/material.acaciadata\"\n\n\
             [surface]\nalpha_mode = {{ kind = \"opaque\" }}\ndouble_sided = false\n",
        ),
    )
    .unwrap();
    let instance_id = service
        .import_file(&instance_path)
        .expect("graph material instance imports")
        .asset_id;
    let transaction = service.begin().expect("inspect material instance import");
    assert_eq!(
        transaction
            .registry()
            .lookup(instance_id)
            .expect("material instance entry")
            .type_name(),
        "acacia.material.materialinstance"
    );
    let instance = acacia_binary::binary_value::decode(
        &std::fs::read(
            transaction
                .output_path(instance_id)
                .expect("resolve material instance artifact path")
                .expect("recorded material instance artifact path"),
        )
        .expect("material instance bytes"),
    )
    .expect("material instance decodes");
    assert_eq!(
        instance.get("shader").and_then(acacia_binary::Value::as_str),
        Some(material_id.to_string().as_str())
    );
}

#[test]
fn reimporting_graph_drops_legacy_view_subasset_from_cache() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let source_path = asset_dir.join("lit.acaciadata");
    let source = shader_graph_source();
    std::fs::write(&source_path, source.source_bytes()).unwrap();

    let target = acacia_asset::ImportTarget::default();
    let service = support::import_service(
        project.path(),
        target.clone(),
        &["acacia-graph", "acacia-rendering", "acacia-rendering3d"],
    );
    let asset_id = service
        .import_file(&source_path)
        .expect("initial Graph import")
        .asset_id;

    let stale_fragment = "graph/view.acaciadata";
    let stale_key = format!("assets/lit.acaciadata#{stale_fragment}");

    let mut write = acacia_asset::ProjectImportStore::begin_write(project.path()).expect("begin write");
    let savepoint = write.begin_savepoint().expect("begin savepoint");
    let stale_file = savepoint.output_dir().join("legacy-view.acaciadata");
    std::fs::write(&stale_file, b"legacy-baked-view").unwrap();
    let prepared = savepoint.prepare(&[stale_file]).expect("prepare legacy view object");
    let stale_sha = prepared
        .outputs()
        .next()
        .expect("prepared output")
        .object_sha256()
        .clone();
    write.publish_savepoint(prepared).expect("publish legacy view object");

    let stale_id = write
        .registry_mut()
        .register_generated_subasset(asset_id, stale_fragment, "acacia.graphview.graphview")
        .expect("seed legacy view registry entry");
    let source_key = write
        .manifest(&target)
        .expect("manifest")
        .record_for_output(asset_id)
        .expect("record for graph")
        .action
        .primary()
        .source_key()
        .clone();
    let mut record = write
        .manifest(&target)
        .expect("manifest")
        .get(&source_key)
        .expect("initial import record")
        .clone();
    record.outputs.push(acacia_asset::ManifestOutput {
        asset_id: stale_id,
        subasset: Some(stale_fragment.to_owned()),
        type_name: "acacia.graphview.graphview".to_owned(),
        object_sha256: stale_sha,
        dependencies: Vec::new(),
        references: Vec::new(),
    });
    let old_importer = record.action.importer();
    let old_action = acacia_asset::ImportActionIdentity::new(
        record.action.primary().clone(),
        record.action.source_inputs().to_vec(),
        record.action.asset_dependencies().to_vec(),
        record.action.settings().clone(),
        record.action.target().clone(),
        acacia_asset::ImporterActionIdentity::new(
            old_importer.importer_id(),
            old_importer.algorithm_version(),
            format!("{}|graph-view:1", old_importer.action_variant()),
            old_importer.package_identity(),
            old_importer.engine_identity(),
            old_importer.implementation().clone(),
        )
        .expect("legacy importer identity"),
    )
    .expect("legacy action identity");
    record.action = old_action;
    write
        .manifest_mut(&target)
        .upsert(record)
        .expect("seed legacy view output");
    write.commit().expect("commit seeded legacy state");

    let reimported = service.import_file(&source_path).expect("reimport Graph");
    assert_eq!(reimported.asset_id, asset_id);

    let transaction = service.begin().expect("inspect reimport");
    assert!(transaction.registry().lookup(asset_id).is_some());
    assert!(transaction.registry().lookup(stale_id).is_none());
    assert!(transaction.registry().lookup_by_path(&stale_key).is_none());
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
        &["acacia-rendering", "acacia-rendering3d"],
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

#[test]
fn graph_reimport_replaces_all_outputs_and_failed_reimport_preserves_last_good() {
    let project = tempfile::tempdir().unwrap();
    let asset_dir = project.path().join("assets");
    std::fs::create_dir_all(&asset_dir).unwrap();
    let texture_path = asset_dir.join("texture.txt");
    let source_path = asset_dir.join("dependent.acaciadata");
    std::fs::write(&texture_path, b"dependency").unwrap();

    let service = support::import_service(
        project.path(),
        acacia_asset::ImportTarget::default(),
        &["acacia-graph", "acacia-rendering", "acacia-rendering3d"],
    );
    let texture_id = service.import_file(&texture_path).expect("dependency imports").asset_id;
    let graph_id = GraphId::new();
    let first_source = dependent_shader_graph_source(graph_id, texture_id, [0.1, 0.2, 0.3, 1.0]);
    std::fs::write(&source_path, first_source.source_bytes()).unwrap();
    let shader_id = service
        .import_file(&source_path)
        .expect("dependent Graph imports")
        .asset_id;

    let raw_shader = || {
        acacia_asset::ProjectImportStore::open(project.path())
            .unwrap()
            .read_raw_output(&acacia_asset::ImportTarget::default(), shader_id)
            .expect("read Stage 1 shader")
            .expect("recorded Stage 1 shader")
    };
    let first_shader = raw_shader();
    let (first_record, first_bytes) = graph_outputs(&service, shader_id);
    assert_eq!(first_record.outputs.len(), 2);
    for output in &first_record.outputs {
        assert_eq!(output.dependencies, [texture_id]);
    }
    let material_id = first_record
        .outputs
        .iter()
        .find(|output| output.type_name == "acacia.material.materialshader")
        .expect("material shader output")
        .asset_id;
    let texture_default = material_shader(&first_bytes[&material_id])
        .properties
        .iter()
        .find(|property| property.name == "Texture")
        .and_then(|property| property.texture_default());
    assert_eq!(texture_default, Some(texture_id));

    let second_color = [0.8, 0.4, 0.2, 1.0];
    let mut second_graph = first_source.graph().clone();
    second_graph.nodes[0].properties.insert(
        descriptor(Keys::PROPERTY_VALUE).unwrap().key,
        GraphValue::Color(second_color),
    );
    second_graph.variables[1].default_value = Some(GraphValue::Color(second_color));
    let second_source = GraphSourceDocument::from_graph(second_graph).unwrap();
    std::fs::write(&source_path, second_source.source_bytes()).unwrap();
    let reimport = service.import_file(&source_path).expect("changed Graph reimports");
    assert!(reimport.executed);

    let (last_good_record, last_good_bytes) = graph_outputs(&service, shader_id);
    assert_eq!(
        first_record
            .outputs
            .iter()
            .map(|output| output.asset_id)
            .collect::<Vec<_>>(),
        last_good_record
            .outputs
            .iter()
            .map(|output| output.asset_id)
            .collect::<Vec<_>>()
    );
    let last_good_shader = raw_shader();
    assert_ne!(first_shader, last_good_shader);
    for outputs in [&first_bytes, &last_good_bytes] {
        let shader = acacia_shader::engine::decode_shader(&outputs[&shader_id]).unwrap();
        assert_eq!(
            acacia_shader::engine::shader_key(&shader).shader,
            format!("project://{shader_id}")
        );
    }
    assert_ne!(first_bytes[&material_id], last_good_bytes[&material_id]);
    let last_good_generation = service.begin().unwrap().base_generation_sha256().cloned();

    let mut invalid_graph = second_source.graph().clone();
    invalid_graph.domain_version += 1;
    let invalid_source = GraphSourceDocument::from_graph(invalid_graph).unwrap();
    std::fs::write(&source_path, invalid_source.source_bytes()).unwrap();
    let error = service
        .import_file(&source_path)
        .expect_err("unsupported domain version must fail reimport");
    assert!(error.to_string().contains("domain version"));

    assert_eq!(raw_shader(), last_good_shader);
    let transaction = service.begin().expect("inspect retained graph import");
    assert_eq!(transaction.base_generation_sha256(), last_good_generation.as_ref());
    assert_eq!(
        transaction
            .manifest()
            .record_for_output(shader_id)
            .expect("last-good graph record"),
        &last_good_record
    );
    for (asset_id, expected) in last_good_bytes {
        let path = transaction
            .output_path(asset_id)
            .expect("resolve retained output")
            .expect("retained output exists");
        assert_eq!(std::fs::read(path).unwrap(), expected);
    }
}
