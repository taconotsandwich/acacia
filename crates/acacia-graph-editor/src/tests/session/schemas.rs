use std::sync::{Arc, Mutex};

use crate::session::GraphEditing;
use crate::snapshot::GraphSnapshot;
use acacia_graph::{
    ConnectionDecision, DynamicPortPolicy, EdgeKindDescriptor, GraphCapabilities, GraphDiagnostic, GraphSchema,
    GraphTemplate, GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeKindDescriptor, PortDescriptor, PortFlags,
    PortOrientation, PropertyChoice, PropertyDescriptor,
};

use super::*;
use crate::session::schemas::{GraphConnectionProposal, GraphSchemaHookError, GraphSchemaHooks};
use acacia_editor::session::AssetCreation;

const DOMAIN: &str = "test.editor.graph";
const NUMBER: &str = "test.editor.graph.node.number";
const TEXT: &str = "test.editor.graph.node.text";
const PRINT: &str = "test.editor.graph.node.print";
const BLEND: &str = "test.editor.graph.node.blend";
const MODE: &str = "test.editor.graph.property.mode";
const TEMPLATE: &str = "test.editor.graph.template.counter";

pub(super) fn port(key: &str, direction: PortDirection, data_type: &str) -> PortDescriptor {
    PortDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: key.to_string(),
        direction,
        data_type: descriptor(data_type).unwrap(),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

pub(super) fn kind(
    key: &str,
    title: &str,
    ports: Vec<PortDescriptor>,
    properties: Vec<PropertyDescriptor>,
) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: descriptor(key).unwrap(),
        version: 3,
        title: title.to_string(),
        category: "Wires".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports,
        properties,
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

pub(super) fn choice(key: &str, label: &str) -> PropertyChoice {
    PropertyChoice {
        value: descriptor(key).unwrap(),
        display_name: label.to_string(),
    }
}

/// Numbers and texts feed a print node that takes either; a blend node has
/// an enum property with declared choices.
fn schema() -> GraphSchema {
    let nodes = vec![
        kind(
            NUMBER,
            "Number",
            vec![port(
                "test.editor.graph.port.number",
                PortDirection::Output,
                "test.editor.graph.type.number",
            )],
            vec![PropertyDescriptor {
                reference: descriptor("test.editor.graph.property.value").unwrap(),
                display_name: "Value".to_string(),
                value_type: descriptor("test.editor.graph.type.number").unwrap(),
                default_value: Some(GraphValue::F64(1.0)),
                required: true,
                choices: Vec::new(),
                blank: None,
                element: None,
                choice_source: None,
            }],
        ),
        kind(
            TEXT,
            "Text",
            vec![port(
                "test.editor.graph.port.text",
                PortDirection::Output,
                "test.editor.graph.type.text",
            )],
            Vec::new(),
        ),
        kind(
            PRINT,
            "Print",
            vec![port(
                "test.editor.graph.port.print",
                PortDirection::Input,
                "test.editor.graph.type.any",
            )],
            Vec::new(),
        ),
        kind(
            BLEND,
            "Blend",
            vec![port(
                "test.editor.graph.port.blend",
                PortDirection::Input,
                "test.editor.graph.type.number",
            )],
            vec![PropertyDescriptor {
                reference: descriptor(MODE).unwrap(),
                display_name: "Mode".to_string(),
                value_type: descriptor("test.editor.graph.type.mode").unwrap(),
                default_value: Some(GraphValue::Enum(descriptor("test.editor.graph.mode.add").unwrap().key)),
                required: true,
                choices: vec![
                    choice("test.editor.graph.mode.add", "Add"),
                    choice("test.editor.graph.mode.multiply", "Multiply"),
                ],
                blank: None,
                element: None,
                choice_source: None,
            }],
        ),
    ];
    let mut document = GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1);
    document.nodes.push(nodes[0].instantiate([0.0, 0.0], None).unwrap());
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: [
            ("test.editor.graph.type.number", "Number"),
            ("test.editor.graph.type.text", "Text"),
            ("test.editor.graph.type.any", "Any"),
        ]
        .into_iter()
        .map(|(key, display_name)| GraphTypeDescriptor {
            reference: descriptor(key).unwrap(),
            display_name: display_name.to_string(),
            color: None,
            variable_type: None,
        })
        .collect(),
        edges: vec![
            EdgeKindDescriptor {
                reference: descriptor("test.editor.graph.edge.text").unwrap(),
                display_name: "Text".to_string(),
                properties: Vec::new(),
                port_types: vec![descriptor("test.editor.graph.type.text").unwrap()],
            },
            EdgeKindDescriptor {
                reference: descriptor("test.editor.graph.edge.value").unwrap(),
                display_name: "Value".to_string(),
                properties: Vec::new(),
                port_types: Vec::new(),
            },
        ],
        nodes,
        templates: vec![GraphTemplate {
            reference: descriptor(TEMPLATE).unwrap(),
            display_name: "Counter Graph".to_string(),
            document,
            name_setting: None,
        }],
    }
}

/// A domain editor whose print inputs take every type, that warns about a
/// graph with nothing to print, and that remembers how many connections it
/// was asked about at once.
#[derive(Debug, Default)]
struct Wires {
    batches: Arc<Mutex<Vec<usize>>>,
}

impl GraphSchemaHooks for Wires {
    fn connections(
        &self,
        graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, GraphSchemaHookError> {
        assert_eq!(graph.domain.key.as_str(), DOMAIN);
        self.batches.lock().unwrap().push(proposals.len());
        Ok(proposals
            .iter()
            .map(|proposal| {
                if proposal.input.port.data_type.key.as_str() == "test.editor.graph.type.any" {
                    ConnectionDecision::Allowed
                } else {
                    acacia_graph::exact_type_connection(proposal.output, proposal.input)
                }
            })
            .collect())
    }

    fn validate(&self, _domain: &str, graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError> {
        let prints = graph.nodes.iter().any(|node| node.kind.key.as_str() == PRINT);
        Ok((!prints)
            .then(|| GraphDiagnostic::warning("wires.no_print", "nothing prints"))
            .into_iter()
            .collect())
    }
}

/// A domain editor whose code has unloaded.
#[derive(Debug)]
struct Unloaded;

impl GraphSchemaHooks for Unloaded {
    fn connections(
        &self,
        _graph: &GraphDocument,
        _proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, GraphSchemaHookError> {
        Err(GraphSchemaHookError::RustEditor(
            acacia_editor_host::managed_editor::RustEditorCallError::Unloaded,
        ))
    }

    fn validate(&self, _domain: &str, _graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError> {
        Err(GraphSchemaHookError::RustEditor(
            acacia_editor_host::managed_editor::RustEditorCallError::Unloaded,
        ))
    }
}

/// A project with the domain's schema installed and the counter template's
/// document open as a Graph source.
fn project(hooks: Box<dyn GraphSchemaHooks + Send>) -> (tempfile::TempDir, EditorSession) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let replaced = session.graphs_mut().replace_graph_schemas(vec![schema()], Some(hooks));
    assert!(replaced.is_success(), "{}", replaced.message);
    let source_file = project_dir.join("assets/graphs/counter.acaciadata");
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();
    let document = schema().templates[0].instantiate("counter");
    let source = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, source.source_bytes()).unwrap();
    assert!(session.refresh_assets().is_success());
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/counter.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset_id).is_success());
    (temp, session)
}

pub(super) fn created_node(session: &mut EditorSession, kind: &str) -> GraphNode {
    let (result, outcome) = session.graphs_mut().create_graph_node(kind, 0.0, 0.0);
    assert!(result.is_success(), "{}", result.message);
    let id = outcome
        .unwrap()
        .created
        .into_iter()
        .find_map(|element| match element {
            GraphElementId::Node(id) => Some(id),
            _ => None,
        })
        .unwrap();
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .node(id)
        .unwrap()
        .clone()
}

pub(super) fn port_id(node: &GraphNode) -> String {
    node.ports[0].id.to_string()
}

#[test]
fn a_schema_gives_its_domain_a_palette_nodes_templates_and_diagnostics() {
    let (_temp, mut session) = project(Box::new(Wires::default()));

    let templates = session.graphs().graph_templates();
    assert_eq!(
        (templates[0].key.as_str(), templates[0].label.as_str()),
        (TEMPLATE, "Counter Graph")
    );
    assert_eq!(session.snapshot().graph_panel().graph_templates, templates);
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "wires.no_print")
    );
    let palette: Vec<_> = session
        .graphs()
        .graph_node_create_options()
        .into_iter()
        .map(|option| (option.kind, option.label, option.category))
        .collect();
    assert_eq!(palette.len(), 4);
    assert_eq!(
        palette[0],
        (NUMBER.to_string(), "Number".to_string(), "Wires".to_string())
    );

    let print = created_node(&mut session, PRINT);
    assert_eq!(print.kind_version, 3);
    assert_eq!(print.ports.len(), 1);
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "wires.no_print")
    );
    let (unknown, _) = session
        .graphs_mut()
        .create_graph_node("test.editor.graph.node.missing", 0.0, 0.0);
    assert!(!unknown.is_success());
    assert!(unknown.message.contains("is not a node kind"), "{}", unknown.message);
    let missing = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: "test.editor.graph.template.none",
    });
    assert!(!missing.is_success());
    assert!(
        missing.message.contains("No loaded graph editor"),
        "{}",
        missing.message
    );
}

#[test]
fn the_domain_decides_connections_and_the_schema_names_their_edge_kind() {
    let hooks = Wires::default();
    let batches = Arc::clone(&hooks.batches);
    let (_temp, mut session) = project(Box::new(hooks));
    let text = created_node(&mut session, TEXT);
    let print = created_node(&mut session, PRINT);
    let blend = created_node(&mut session, BLEND);
    let number = session.graphs().graph_snapshot().unwrap().document.nodes[0].clone();

    let candidates = [port_id(&print), port_id(&blend), port_id(&text)];
    batches.lock().unwrap().clear();
    assert_eq!(
        session.graphs().graph_connectable_ports(&port_id(&text), &candidates),
        [port_id(&print)]
    );
    assert_eq!(*batches.lock().unwrap(), [2]);
    assert!(
        session
            .graphs()
            .graph_ports_can_connect(&port_id(&number), &port_id(&blend))
    );

    let (connected, _) = session
        .graphs_mut()
        .connect_graph_ports(&port_id(&text), &port_id(&print));
    assert!(connected.is_success(), "{}", connected.message);
    let (refused, _) = session
        .graphs_mut()
        .connect_graph_ports(&port_id(&text), &port_id(&blend));
    assert!(!refused.is_success());
    assert!(refused.message.contains("not compatible"), "{}", refused.message);
    let (number_edge, _) = session
        .graphs_mut()
        .connect_graph_ports(&port_id(&number), &port_id(&blend));
    assert!(number_edge.is_success(), "{}", number_edge.message);
    let edges: Vec<_> = session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .edges
        .iter()
        .map(|edge| edge.kind.key.to_string())
        .collect();
    assert_eq!(edges, ["test.editor.graph.edge.text", "test.editor.graph.edge.value"]);
}

#[test]
fn an_enum_property_offers_the_choices_its_schema_declares() {
    let (_temp, mut session) = project(Box::new(Wires::default()));
    let blend = created_node(&mut session, BLEND);

    let options: Vec<_> = session
        .graphs()
        .graph_node_property_options(&blend.id.to_string(), MODE)
        .into_iter()
        .map(|option| (option.label, option.selected))
        .collect();

    assert_eq!(options, [("Add".to_string(), true), ("Multiply".to_string(), false)]);
}

#[test]
fn an_unloaded_domain_editor_refuses_connections_and_says_why() {
    let (_temp, mut session) = project(Box::new(Wires::default()));
    let text = created_node(&mut session, TEXT);
    let print = created_node(&mut session, PRINT);

    let replaced = session
        .graphs_mut()
        .replace_graph_schemas(vec![schema()], Some(Box::new(Unloaded)));
    assert!(replaced.is_success(), "{}", replaced.message);

    assert!(
        !session
            .graphs()
            .graph_ports_can_connect(&port_id(&text), &port_id(&print))
    );
    let (refused, _) = session
        .graphs_mut()
        .connect_graph_ports(&port_id(&text), &port_id(&print));
    assert!(
        refused.message.contains("The Rust editor code has unloaded"),
        "{}",
        refused.message
    );
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "graph.domain_unavailable")
    );
}

#[test]
fn without_a_schema_the_palette_offers_the_kinds_the_graph_holds() {
    let (_temp, mut session) = project(Box::new(Wires::default()));

    session.graphs_mut().replace_graph_schemas(Vec::new(), None);

    assert!(session.graphs().graph_templates().is_empty());
    let palette = session.graphs().graph_node_create_options();
    assert_eq!(palette.len(), 1);
    assert_eq!(palette[0].kind, NUMBER);
    assert_eq!(palette[0].category, "Graph");
    let bare = created_node(&mut session, "test.editor.graph.node.anything");
    assert!(bare.ports.is_empty());
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .diagnostics
            .iter()
            .all(|diagnostic| diagnostic.code != "wires.no_print")
    );
}
