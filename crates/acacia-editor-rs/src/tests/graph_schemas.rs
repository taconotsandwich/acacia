use std::collections::BTreeSet;

use acacia_core::{PortCapacity, PortDirection};
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DynamicPortPolicy, GraphCapabilities, GraphDiagnostic, GraphDiagnostics,
    GraphDocument, GraphNode, GraphSchema, GraphSchemaProvider, NodeCapabilities, NodeKindDescriptor, PortDescriptor,
    PortFlags, PortOrientation, descriptor, exact_type_connection,
};

use crate::{EditorPluginSession, Value, graph_schema, json, plugins::PluginScope};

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
        types: Vec::new(),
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
    trybuild::TestCases::new().compile_fail("tests/fixtures/graph_schema_without_domain.rs");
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
