use std::collections::BTreeSet;

use acacia_core::{AssetId, PortCapacity, PortDirection};
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DynamicPortPolicy, GraphCapabilities, GraphDiagnostic, GraphDiagnostics,
    GraphDocument, GraphLiveAdapter, GraphLiveContext, GraphLiveReading, GraphLiveRecord, GraphLiveRevision,
    GraphLiveSnapshot, GraphLiveStatus, GraphLiveTargetReading, GraphNode, GraphNodeLiveState, GraphNodePreviewAnswer,
    GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest, GraphSchema, GraphSchemaProvider,
    GraphSessionId, GraphTypeDescriptor, NodeCapabilities, NodeKindDescriptor, PortDescriptor, PortFlags,
    PortOrientation, descriptor, exact_type_connection,
};

use crate::{
    EditorPluginSession, Value, graph_live_adapter, graph_node_preview_provider, graph_schema, json,
    plugins::PluginScope,
};

const ANY: &str = "test.editor.rs.graph.type.any";
const FLOAT: &str = "test.editor.rs.graph.type.float";
const TEXT: &str = "test.editor.rs.graph.type.text";

fn port(key: &str, direction: PortDirection, data_type: &str) -> PortDescriptor {
    PortDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: key.to_string(),
        direction,
        data_type: descriptor(data_type).unwrap(),
        capacity: PortCapacity::Single,
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

fn node_kind(key: &str, ports: Vec<PortDescriptor>) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: descriptor(key).unwrap(),
        version: 1,
        title: key.to_string(),
        category: "Test".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports,
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

fn wire_schema(domain: &str) -> GraphSchema {
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor(domain).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: [(FLOAT, "Float"), (TEXT, "Text"), (ANY, "Any")]
            .into_iter()
            .map(|(key, display_name)| GraphTypeDescriptor {
                reference: descriptor(key).unwrap(),
                display_name: display_name.to_string(),
                color: None,
                variable_type: None,
            })
            .collect(),
        edges: Vec::new(),
        nodes: vec![
            node_kind(
                "test.editor.rs.graph.node.number",
                vec![port("test.editor.rs.graph.port.number", PortDirection::Output, FLOAT)],
            ),
            node_kind(
                "test.editor.rs.graph.node.label",
                vec![port("test.editor.rs.graph.port.label", PortDirection::Output, TEXT)],
            ),
            node_kind(
                "test.editor.rs.graph.node.print",
                vec![port("test.editor.rs.graph.port.print", PortDirection::Input, ANY)],
            ),
        ],
        templates: Vec::new(),
    }
}

/// A domain whose `any` inputs take every type.
#[derive(Default)]
struct Wires;

#[graph_schema("test.editor.rs.graph")]
impl GraphSchemaProvider for Wires {
    fn schema(&self) -> GraphSchema {
        wire_schema("test.editor.rs.graph")
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        if graph.nodes.is_empty() {
            out.push(GraphDiagnostic::warning("wires.empty", "nothing to print"));
        }
    }

    /// An input takes one wire; an `any` input takes every type.
    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        if graph.edges.iter().any(|edge| edge.to.port == Some(input.port.id)) {
            ConnectionDecision::Rejected {
                code: "wires.occupied".to_string(),
                message: "the input already has a wire".to_string(),
            }
        } else if input.port.data_type.key.as_str() == ANY {
            ConnectionDecision::Allowed
        } else {
            exact_type_connection(output, input)
        }
    }
}

/// A provider whose schema names a domain other than the one it declares.
#[derive(Default)]
struct Mislabelled;

#[graph_schema("test.editor.rs.mislabelled")]
impl GraphSchemaProvider for Mislabelled {
    fn schema(&self) -> GraphSchema {
        wire_schema("test.editor.rs.elsewhere")
    }
}

#[derive(Default)]
struct WiresLiveAdapter;

#[graph_live_adapter("test.editor.rs.graph")]
impl GraphLiveAdapter for WiresLiveAdapter {
    fn graph_domain(&self) -> &str {
        "test.editor.rs.graph"
    }

    fn inspection_domain(&self) -> &str {
        "test.editor.rs.runtime"
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &GraphLiveSnapshot,
    ) -> Result<GraphLiveReading, Box<dyn std::error::Error + Send + Sync>> {
        if snapshot.domain == "fail.domain" {
            return Err("snapshot decode failed".into());
        }
        let mut targets = Vec::new();
        for record in &snapshot.records {
            let mut nodes = std::collections::BTreeMap::new();
            if let Some(first) = context.document.nodes.first() {
                nodes.insert(
                    first.id,
                    GraphNodeLiveState {
                        status: GraphLiveStatus::Active,
                        progress: Some(0.5),
                        value: Some(format!("bytes:{}", record.payload.len())),
                        diagnostic: None,
                    },
                );
            }
            targets.push(GraphLiveTargetReading {
                entity: record.entity,
                running_revision: record.graph_revision.map(|revision| revision.revision),
                stale: false,
                nodes,
                edges: std::collections::BTreeMap::new(),
                diagnostic: None,
            });
        }
        Ok(GraphLiveReading {
            authored_revision: Some(u64::from(context.document.domain_version)),
            targets,
        })
    }
}

#[derive(Default)]
struct MislabelledLiveAdapter;

#[graph_live_adapter("test.editor.rs.mislabelled_live")]
impl GraphLiveAdapter for MislabelledLiveAdapter {
    fn graph_domain(&self) -> &str {
        "test.editor.rs.other_live"
    }

    fn inspection_domain(&self) -> &str {
        "test.editor.rs.other_runtime"
    }

    fn map_snapshot(
        &self,
        _context: &GraphLiveContext<'_>,
        _snapshot: &GraphLiveSnapshot,
    ) -> Result<GraphLiveReading, Box<dyn std::error::Error + Send + Sync>> {
        Ok(GraphLiveReading::default())
    }
}

#[derive(Default)]
struct WiresPreviewProvider;

#[graph_node_preview_provider("test.editor.rs.graph")]
impl GraphNodePreviewProvider for WiresPreviewProvider {
    fn graph_domain(&self) -> &str {
        "test.editor.rs.graph"
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        GraphNodePreviewAnswer {
            node: request.node,
            payload: GraphNodePreviewPayload::Rgba8 {
                width: 1,
                height: 1,
                pixels: vec![9, 8, 7, 255],
            },
        }
    }
}

#[derive(Default)]
struct MislabelledPreviewProvider;

#[graph_node_preview_provider("test.editor.rs.mislabelled_preview")]
impl GraphNodePreviewProvider for MislabelledPreviewProvider {
    fn graph_domain(&self) -> &str {
        "test.editor.rs.other_preview"
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        GraphNodePreviewAnswer {
            node: request.node,
            payload: GraphNodePreviewPayload::Unavailable,
        }
    }
}

fn session() -> EditorPluginSession {
    EditorPluginSession::new(|_, _| panic!("A graph schema called the host"))
}

fn node(schema: &GraphSchema, key: &str) -> GraphNode {
    schema
        .node_kind(&descriptor(key).unwrap().key)
        .unwrap()
        .instantiate([0.0, 0.0], None)
        .unwrap()
}

fn first_port(node: &GraphNode) -> Value {
    json!(node.ports[0].id)
}

fn graph(nodes: Vec<GraphNode>) -> GraphDocument {
    let mut graph = GraphDocument::new(
        acacia_graph::GraphId::new(),
        descriptor("test.editor.rs.graph").unwrap(),
        1,
    );
    graph.nodes = nodes;
    graph
}

#[test]
fn a_session_reads_each_declared_schema_and_reports_a_mislabelled_one() {
    let reply = session().call("graphSchemas", &Value::Null).unwrap();

    let schemas: Vec<GraphSchema> = serde_json::from_value(reply["schemas"].clone()).unwrap();
    assert_eq!(schemas, [wire_schema("test.editor.rs.graph")]);
    let failures = reply["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1);
    let failure = failures[0].as_str().unwrap();
    assert!(
        failure.contains("test.editor.rs.mislabelled") && failure.contains("test.editor.rs.elsewhere"),
        "{failure}"
    );
}

#[test]
fn a_session_reads_only_the_schemas_of_its_plugins() {
    let scope = PluginScope::only(&BTreeSet::from(["another_plugin".to_string()]));

    let reply = crate::graph_schemas::schemas(&scope);

    assert_eq!(reply, json!({"schemas": [], "failures": []}));
}

#[test]
fn the_provider_decides_each_proposed_connection_of_the_graph_in_order() {
    let schema = wire_schema("test.editor.rs.graph");
    let number = node(&schema, "test.editor.rs.graph.node.number");
    let label = node(&schema, "test.editor.rs.graph.node.label");
    let print = node(&schema, "test.editor.rs.graph.node.print");
    let mut strict = print.clone();
    strict.id = acacia_graph::NodeId::new();
    strict.ports[0].id = acacia_graph::PortId::new();
    strict.ports[0].data_type = descriptor(FLOAT).unwrap();
    let wired = node(&schema, "test.editor.rs.graph.node.print");
    let mut document = graph(vec![
        number.clone(),
        label.clone(),
        print.clone(),
        strict.clone(),
        wired.clone(),
    ]);
    document.edges.push(acacia_graph::GraphEdge {
        id: acacia_graph::EdgeId::new(),
        kind: descriptor("test.editor.rs.graph.edge").unwrap(),
        from: acacia_graph::GraphEndpoint {
            node: number.id,
            port: Some(number.ports[0].id),
        },
        to: acacia_graph::GraphEndpoint {
            node: wired.id,
            port: Some(wired.ports[0].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });

    let decisions = session()
        .call(
            "graphConnections",
            &json!({
                "domain": "test.editor.rs.graph",
                "graph": document,
                "proposals": [
                    {"output": first_port(&label), "input": first_port(&print)},
                    {"output": first_port(&number), "input": first_port(&strict)},
                    {"output": first_port(&label), "input": first_port(&strict)},
                    {"output": first_port(&label), "input": first_port(&wired)},
                ],
            }),
        )
        .unwrap();

    let decisions: Vec<ConnectionDecision> = serde_json::from_value(decisions).unwrap();
    assert_eq!(decisions[0], ConnectionDecision::Allowed);
    assert_eq!(decisions[1], ConnectionDecision::Allowed);
    assert!(matches!(
        &decisions[2],
        ConnectionDecision::Rejected { code, .. } if code == "graph.port_type"
    ));
    assert!(matches!(
        &decisions[3],
        ConnectionDecision::Rejected { code, .. } if code == "wires.occupied"
    ));
}

#[test]
fn a_proposal_names_ports_of_its_graph() {
    let schema = wire_schema("test.editor.rs.graph");
    let label = node(&schema, "test.editor.rs.graph.node.label");
    let print = node(&schema, "test.editor.rs.graph.node.print");

    let error = session()
        .call(
            "graphConnections",
            &json!({
                "domain": "test.editor.rs.graph",
                "graph": graph(vec![label.clone()]),
                "proposals": [{"output": first_port(&label), "input": first_port(&print)}],
            }),
        )
        .unwrap_err();

    assert!(
        matches!(error, crate::EditorSessionError::GraphPortNotFound { .. }),
        "{error}"
    );
    let unknown = session()
        .call(
            "graphConnections",
            &json!({"domain": "test.editor.rs.unknown", "graph": graph(Vec::new()), "proposals": []}),
        )
        .unwrap_err();
    assert!(
        matches!(
            unknown,
            crate::EditorSessionError::GraphSchemaNotFound { ref domain }
                if domain == "test.editor.rs.unknown"
        ),
        "{unknown}"
    );
}

#[test]
fn the_provider_validates_a_document() {
    let graph = GraphDocument::new(
        acacia_graph::GraphId::new(),
        descriptor("test.editor.rs.graph").unwrap(),
        1,
    );

    let diagnostics = session()
        .call(
            "graphValidate",
            &json!({"domain": "test.editor.rs.graph", "graph": graph}),
        )
        .unwrap();

    let diagnostics: Vec<GraphDiagnostic> = serde_json::from_value(diagnostics).unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].code, "wires.empty");
}

#[test]
fn a_graph_schema_without_its_domain_is_a_compile_error() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/fixtures/graph_schema_without_domain.rs");
    cases.compile_fail("tests/fixtures/graph_live_adapter_without_domain.rs");
    cases.compile_fail("tests/fixtures/graph_node_preview_provider_without_domain.rs");
}

#[test]
fn live_adapters_list_map_snapshots_and_report_mislabelled_or_missing_domains() {
    let reply = session().call("graphLiveAdapters", &Value::Null).unwrap();
    assert_eq!(
        reply["adapters"],
        json!([{"domain": "test.editor.rs.graph", "inspectionDomain": "test.editor.rs.runtime"}])
    );
    let failures = reply["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0]
            .as_str()
            .unwrap()
            .contains("test.editor.rs.mislabelled_live")
    );

    let scope = PluginScope::only(&BTreeSet::from(["another_plugin".to_string()]));
    assert_eq!(
        crate::graph_schemas::live_adapters(&scope),
        json!({"adapters": [], "failures": []})
    );

    let schema = wire_schema("test.editor.rs.graph");
    let number = node(&schema, "test.editor.rs.graph.node.number");
    let number_id = number.id;
    let document = graph(vec![number]);
    let asset_id = AssetId::new();
    let entity = GraphSessionId::new().as_uuid();
    let snapshot = GraphLiveSnapshot {
        session: GraphSessionId::new().as_uuid(),
        domain: "test.editor.rs.runtime".to_string(),
        frame: 7,
        records: vec![GraphLiveRecord {
            entity,
            graph_revision: Some(GraphLiveRevision {
                graph: asset_id.value(),
                revision: 5,
            }),
            execution: Some(1),
            source_node: None,
            payload: vec![1, 2, 3],
        }],
    };
    let reply = session()
        .call(
            "graphLiveMapSnapshot",
            &json!({
                "domain": "test.editor.rs.graph",
                "assetId": asset_id,
                "document": document,
                "snapshot": snapshot,
            }),
        )
        .unwrap();
    let reading: GraphLiveReading = serde_json::from_value(reply).unwrap();
    assert_eq!(reading.authored_revision, Some(1));
    assert_eq!(reading.targets.len(), 1);
    assert_eq!(reading.targets[0].entity, entity);
    assert_eq!(reading.targets[0].running_revision, Some(5));
    assert_eq!(
        reading.targets[0].nodes.get(&number_id).unwrap().value.as_deref(),
        Some("bytes:3")
    );

    let mut failing_snapshot = snapshot;
    failing_snapshot.domain = "fail.domain".to_string();
    let callback_error = session()
        .call(
            "graphLiveMapSnapshot",
            &json!({
                "domain": "test.editor.rs.graph",
                "assetId": asset_id,
                "document": document,
                "snapshot": failing_snapshot,
            }),
        )
        .unwrap_err();
    assert!(
        matches!(callback_error, crate::EditorSessionError::Callback(_)),
        "{callback_error}"
    );

    let unknown = session()
        .call(
            "graphLiveMapSnapshot",
            &json!({
                "domain": "absent",
                "assetId": asset_id,
                "document": document,
                "snapshot": GraphLiveSnapshot::default(),
            }),
        )
        .unwrap_err();
    assert!(
        matches!(
            unknown,
            crate::EditorSessionError::GraphLiveAdapterNotFound { ref domain } if domain == "absent"
        ),
        "{unknown}"
    );
}

#[test]
fn node_preview_providers_list_compute_previews_and_report_mislabelled_or_missing_domains() {
    let reply = session().call("graphNodePreviewProviders", &Value::Null).unwrap();
    assert_eq!(reply["providers"], json!([{"domain": "test.editor.rs.graph"}]));
    let failures = reply["failures"].as_array().unwrap();
    assert_eq!(failures.len(), 1);
    assert!(
        failures[0]
            .as_str()
            .unwrap()
            .contains("test.editor.rs.mislabelled_preview")
    );

    let scope = PluginScope::only(&BTreeSet::from(["another_plugin".to_string()]));
    assert_eq!(
        crate::graph_schemas::node_preview_providers(&scope),
        json!({"providers": [], "failures": []})
    );

    let request = GraphNodePreviewRequest {
        session: GraphSessionId::new(),
        asset_id: AssetId::new(),
        node: acacia_graph::NodeId::new(),
        node_kind: descriptor("test.editor.rs.graph.node.number").unwrap(),
    };
    let reply = session()
        .call(
            "graphNodePreview",
            &json!({
                "domain": "test.editor.rs.graph",
                "request": request,
            }),
        )
        .unwrap();
    let answer: GraphNodePreviewAnswer = serde_json::from_value(reply).unwrap();
    assert_eq!(answer.node, request.node);
    assert_eq!(
        answer.payload,
        GraphNodePreviewPayload::Rgba8 {
            width: 1,
            height: 1,
            pixels: vec![9, 8, 7, 255],
        }
    );

    let unknown = session()
        .call(
            "graphNodePreview",
            &json!({
                "domain": "absent",
                "request": request,
            }),
        )
        .unwrap_err();
    assert!(
        matches!(
            unknown,
            crate::EditorSessionError::GraphNodePreviewProviderNotFound { ref domain } if domain == "absent"
        ),
        "{unknown}"
    );
}

#[test]
fn a_property_choice_reaches_the_provider_of_its_domain_or_says_why_not() {
    let session = session();

    let refused = session
        .call(
            "graphPropertyChoices",
            &json!({"domain": "test.editor.rs.graph", "source": "names", "files": []}),
        )
        .unwrap_err();
    assert!(
        matches!(
            refused,
            crate::EditorSessionError::Callback(ref error)
                if error.downcast_ref::<acacia_graph::PropertyChoicesError>().is_some_and(|e| matches!(
                    e,
                    acacia_graph::PropertyChoicesError::UnsupportedSource { name } if name == "names"
                ))
        ),
        "{refused}"
    );

    let unknown = session
        .call(
            "graphPropertyChoices",
            &json!({"domain": "absent", "source": "names", "files": []}),
        )
        .unwrap_err();
    assert!(
        matches!(unknown, crate::EditorSessionError::GraphSchemaNotFound { ref domain } if domain == "absent"),
        "{unknown}"
    );

    let unnamed = session
        .call(
            "graphPropertyChoices",
            &json!({"domain": "test.editor.rs.graph", "files": []}),
        )
        .unwrap_err();
    assert!(
        matches!(
            unnamed,
            crate::EditorSessionError::MissingArgument { name: "choice source" }
        ),
        "{unnamed}"
    );
}
