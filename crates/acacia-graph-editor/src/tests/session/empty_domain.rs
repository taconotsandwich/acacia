//! A graph domain created empty and authored only through what its schema
//! declares, along the session paths the editor's panels call.

use crate::session::GraphEditing;
use acacia_graph::{
    DescriptorKey, EdgeKindDescriptor, GraphCapabilities, GraphSchema, GraphTemplate, GraphValue,
    PropertyChoice, PropertyDescriptor,
};

use super::schemas::{choice, created_node, kind, port, port_id};
use super::*;
use crate::graph_authoring::GraphImportState;
use acacia_editor::session::AssetCreation;

const DOMAIN: &str = "test.editor.authored";
const TEMPLATE: &str = "test.editor.authored.template.empty";
const EDGE: &str = "test.editor.authored.edge.value";
const SOURCE: &str = "test.editor.authored.node.source";
const TEXT: &str = "test.editor.authored.node.text";
const SINK: &str = "test.editor.authored.node.sink";
const CHILD: &str = "test.editor.authored.node.child";
const GAIN: &str = "test.editor.authored.property.gain";
const OFFSET: &str = "test.editor.authored.property.offset";
const MODE: &str = "test.editor.authored.property.mode";
const NOTE: &str = "test.editor.authored.property.note";
const ADD: &str = "test.editor.authored.mode.add";
const MULTIPLY: &str = "test.editor.authored.mode.multiply";

pub(super) fn property(
    key: &str,
    label: &str,
    default_value: Option<GraphValue>,
    choices: Vec<PropertyChoice>,
) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: label.to_string(),
        value_type: descriptor("test.editor.authored.type.field").unwrap(),
        default_value,
        required: true,
        choices,
        blank: None,
        element: None,
        choice_source: None,
    }
}

/// Sources feed sinks by type. A source's gain has a default; a sink's mode
/// has only choices and its note neither; a child needs a sink to live in.
pub(super) fn schema() -> GraphSchema {
    let mut child = kind(CHILD, "Child", Vec::new(), Vec::new());
    child.semantic_parents = vec![descriptor(SINK).unwrap()];
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: vec![EdgeKindDescriptor {
            reference: descriptor(EDGE).unwrap(),
            display_name: "Value".to_string(),
            properties: Vec::new(),
            port_types: Vec::new(),
        }],
        nodes: vec![
            kind(
                SOURCE,
                "Source",
                vec![port(
                    "test.editor.authored.port.source",
                    PortDirection::Output,
                    "test.editor.authored.type.number",
                )],
                vec![property(
                    GAIN,
                    "Gain",
                    Some(GraphValue::F64(0.5)),
                    Vec::new(),
                )],
            ),
            kind(
                TEXT,
                "Text",
                vec![port(
                    "test.editor.authored.port.text",
                    PortDirection::Output,
                    "test.editor.authored.type.text",
                )],
                Vec::new(),
            ),
            kind(
                SINK,
                "Sink",
                vec![port(
                    "test.editor.authored.port.sink",
                    PortDirection::Input,
                    "test.editor.authored.type.number",
                )],
                vec![
                    property(
                        MODE,
                        "Mode",
                        None,
                        vec![choice(ADD, "Add"), choice(MULTIPLY, "Multiply")],
                    ),
                    property(NOTE, "Note", None, Vec::new()),
                ],
            ),
            child,
        ],
        templates: vec![GraphTemplate {
            reference: descriptor(TEMPLATE).unwrap(),
            display_name: "Empty Graph".to_string(),
            document: GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1),
            name_setting: None,
        }],
    }
}

/// A project that has just created its graph from the schema's template. No
/// hooks are installed: the domain is its schema alone.
pub(super) fn created_from(schema: GraphSchema) -> (tempfile::TempDir, EditorSession) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session
        .graphs_mut()
        .replace_graph_schemas(vec![schema], None);
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: TEMPLATE,
    });
    assert!(created.is_success(), "{}", created.message);
    (temp, session)
}

pub(super) fn key(text: &str) -> DescriptorKey {
    DescriptorKey::new(text).unwrap()
}

pub(super) fn node(session: &EditorSession, id: NodeId) -> GraphNode {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .document
        .node(id)
        .unwrap()
        .clone()
}

/// The properties the session reports `node` as needing a value for.
pub(super) fn missing(session: &EditorSession, node: NodeId) -> Vec<String> {
    session
        .graphs()
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic.code == "graph.required_property"
                && diagnostic.element == Some(GraphElementId::Node(node))
        })
        .map(|diagnostic| diagnostic.property.as_ref().unwrap().key.to_string())
        .collect()
}

#[test]
fn an_empty_graph_is_created_and_authored_from_its_schema_alone() {
    let (_temp, mut session) = created_from(schema());
    assert_eq!(session.graphs().graph_templates()[0].key, TEMPLATE);
    let empty = session.graphs().graph_snapshot().unwrap();
    assert!(empty.document.nodes.is_empty());
    assert_eq!(empty.import_state, GraphImportState::Imported);
    assert!(empty.diagnostics.is_empty(), "{:?}", empty.diagnostics);
    assert_eq!(empty.schema.unwrap().domain.key.as_str(), DOMAIN);

    let source = created_node(&mut session, SOURCE);
    let text = created_node(&mut session, TEXT);
    let sink = created_node(&mut session, SINK);
    assert_eq!(source.properties[&key(GAIN)], GraphValue::F64(0.5));
    assert_eq!(
        sink.ports[0].data_type.key.as_str(),
        "test.editor.authored.type.number"
    );

    let (edited, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&source.id.to_string(), GAIN, "2.5");
    assert!(edited.is_success(), "{}", edited.message);
    let (invalid, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&source.id.to_string(), GAIN, "loud");
    assert!(!invalid.is_success());
    assert_eq!(
        node(&session, source.id).properties[&key(GAIN)],
        GraphValue::F64(2.5)
    );
    let (chosen, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&sink.id.to_string(), MODE, MULTIPLY);
    assert!(chosen.is_success(), "{}", chosen.message);

    let (mismatched, _) = session
        .graphs_mut()
        .connect_graph_ports(&port_id(&text), &port_id(&sink));
    assert!(!mismatched.is_success());
    assert!(
        mismatched.message.contains("not compatible"),
        "{}",
        mismatched.message
    );
    let (connected, _) = session
        .graphs_mut()
        .connect_graph_ports(&port_id(&source), &port_id(&sink));
    assert!(connected.is_success(), "{}", connected.message);

    let authored = session.graphs().graph_snapshot().unwrap();
    assert_eq!(authored.document.edges.len(), 1);
    assert_eq!(authored.document.edges[0].kind.key.as_str(), EDGE);
    assert_eq!(authored.import_state, GraphImportState::Imported);
    let saved = GraphSourceDocument::parse(&std::fs::read(&authored.source_path).unwrap())
        .unwrap()
        .into_graph();
    assert_eq!(saved, authored.document);

    assert!(session.undo().is_success());
    assert!(
        session
            .graphs()
            .graph_snapshot()
            .unwrap()
            .document
            .edges
            .is_empty()
    );
    assert!(session.redo().is_success());
    assert_eq!(
        session.graphs().graph_snapshot().unwrap().document,
        authored.document
    );
}

/// Undo takes a Graph made from a template out of the project and closes it,
/// with nothing to warn about; redo puts it back as it was made. Selecting
/// the new Graph is a step of its own, as every selection is.
#[test]
fn creating_a_graph_from_a_template_is_one_undo_step() {
    let (_temp, mut session) = created_from(schema());
    let created = session.graphs().graph_snapshot().unwrap();
    let asset = created.asset_id.to_string();
    let label = session.snapshot().undo_label;
    assert!(label.starts_with("Select asset "), "{label}");
    assert!(session.undo().is_success());
    let label = session.snapshot().undo_label;
    assert!(label.starts_with("Create Graph "), "{label}");
    assert!(
        session.graphs().graph_snapshot().is_some(),
        "the Graph is still open"
    );
    let warnings = |session: &EditorSession| {
        session
            .snapshot()
            .console_entries
            .into_iter()
            .filter(|entry| entry.level != acacia_editor::state::ConsoleLevel::Info)
            .count()
    };
    let warned = warnings(&session);

    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert!(!created.source_path.exists());
    assert!(session.graphs().graph_snapshot().is_none());
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .all(|entry| entry.id != asset)
    );
    assert_eq!(warnings(&session), warned);

    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert!(created.source_path.exists());
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|entry| entry.id == asset)
    );
    assert_eq!(warnings(&session), warned);
}

#[test]
fn the_palette_offers_only_kinds_a_graph_can_hold_at_its_top_level() {
    let (_temp, mut session) = created_from(schema());
    let palette: Vec<_> = session
        .graphs()
        .graph_node_create_options()
        .into_iter()
        .map(|option| option.kind)
        .collect();
    assert_eq!(palette, [SOURCE, TEXT, SINK]);
    let (refused, _) = session.graphs_mut().create_graph_node(CHILD, 0.0, 0.0);
    assert!(!refused.is_success());
    assert!(
        refused.message.contains("semantic parents"),
        "{}",
        refused.message
    );
}

#[test]
fn a_required_property_is_diagnosed_until_it_has_a_value() {
    let (_temp, mut session) = created_from(schema());
    let sink = created_node(&mut session, SINK);
    assert!(sink.properties.is_empty());
    assert_eq!(missing(&session, sink.id), [MODE, NOTE]);
    let (chosen, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&sink.id.to_string(), MODE, ADD);
    assert!(chosen.is_success(), "{}", chosen.message);
    assert_eq!(missing(&session, sink.id), [NOTE]);
}

#[test]
fn an_unset_enum_lists_its_choices_with_none_selected_until_one_is_set() {
    let (_temp, mut session) = created_from(schema());
    let sink = created_node(&mut session, SINK).id.to_string();
    let options = |session: &EditorSession| {
        session
            .graphs()
            .graph_node_property_options(&sink, MODE)
            .into_iter()
            .map(|option| (option.value, option.label, option.selected))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        options(&session),
        [
            (ADD.to_string(), "Add".to_string(), false),
            (MULTIPLY.to_string(), "Multiply".to_string(), false),
        ]
    );
    let (chosen, _) = session
        .graphs_mut()
        .set_graph_node_property_by_text(&sink, MODE, MULTIPLY);
    assert!(chosen.is_success(), "{}", chosen.message);
    assert_eq!(
        options(&session),
        [
            (ADD.to_string(), "Add".to_string(), false),
            (MULTIPLY.to_string(), "Multiply".to_string(), true),
        ]
    );
}

#[test]
fn a_property_a_saved_node_lacks_is_edited_from_its_declared_default() {
    let mut schema = schema();
    schema.nodes[0].properties.push(property(
        OFFSET,
        "Offset",
        Some(GraphValue::Vec2([1.0, 2.0])),
        Vec::new(),
    ));
    let mut saved = schema.nodes[0].instantiate([0.0, 0.0], None).unwrap();
    saved.properties.clear();
    schema.templates[0].document.nodes.push(saved);
    let (_temp, mut session) = created_from(schema);
    let source = session.graphs().graph_snapshot().unwrap().document.nodes[0].id;

    let (refused, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&source.to_string(), GAIN, "loud");
    assert!(!refused.is_success());
    let (edited, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&source.to_string(), GAIN, "0.25");
    assert!(edited.is_success(), "{}", edited.message);
    let (component, _) = session
        .graphs_mut()
        .set_graph_node_property_component_by_text(&source.to_string(), OFFSET, 1, "9");
    assert!(component.is_success(), "{}", component.message);
    let properties = node(&session, source).properties;
    assert_eq!(properties[&key(GAIN)], GraphValue::F64(0.25));
    assert_eq!(properties[&key(OFFSET)], GraphValue::Vec2([1.0, 9.0]));
}

#[test]
fn a_property_with_no_default_or_choices_has_no_field_and_stays_diagnosed() {
    let (_temp, mut session) = created_from(schema());
    let sink = created_node(&mut session, SINK);
    let (refused, _) =
        session
            .graphs_mut()
            .set_graph_node_property_by_text(&sink.id.to_string(), NOTE, "hello");
    assert!(!refused.is_success());
    assert!(
        refused.message.contains("has no authored property"),
        "{}",
        refused.message
    );
    assert!(
        session
            .graphs()
            .graph_node_property_options(&sink.id.to_string(), NOTE)
            .is_empty()
    );
    assert_eq!(missing(&session, sink.id), [MODE, NOTE]);
}
