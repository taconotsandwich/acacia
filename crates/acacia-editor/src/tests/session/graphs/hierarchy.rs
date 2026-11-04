//! A small domain of states, the transitions between them and containers that
//! hold nested regions, authored along the session paths the editor's panels call.

use std::collections::BTreeSet;

use acacia_graph::{
    ConnectionDecision, DescriptorKey, EdgeKindDescriptor, GraphCapabilities, GraphDiagnostic,
    GraphListValue, GraphSchema, GraphTemplate, GraphValue, PropertyChoice, PropertyDescriptor,
};

use super::schemas::{choice, created_node, kind, port};
use super::*;
use crate::session::{AssetCreation, GraphConnectionProposal, GraphSchemaHooks};
use crate::state::ComponentArrayOp;

#[path = "hierarchy/moves.rs"]
mod moves;
#[path = "hierarchy/reveal.rs"]
mod reveal;

/// The domain the fixture import worker compiles.
const DOMAIN: &str = "test.editor.authored";
const TEMPLATE: &str = "test.editor.authored.template.states";
const FLOW: &str = "test.editor.authored.type.flow";
const TRANSITION: &str = "test.editor.authored.edge.transition";
const STATE: &str = "test.editor.authored.node.state";
const MACHINE: &str = "test.editor.authored.node.machine";
const SEQUENCE: &str = "test.editor.authored.node.sequence";
const INNER: &str = "test.editor.authored.node.inner";
const STEP: &str = "test.editor.authored.node.step";
const WEIGHT: &str = "test.editor.authored.property.weight";
const OFFSET: &str = "test.editor.authored.property.offset";
const DELAYS: &str = "test.editor.authored.property.delays";
const TRIGGER: &str = "test.editor.authored.property.trigger";
const ON_ENTER: &str = "test.editor.authored.trigger.enter";
const ON_EXIT: &str = "test.editor.authored.trigger.exit";

fn flow_ports() -> Vec<acacia_graph::PortDescriptor> {
    [
        ("test.editor.authored.port.in", PortDirection::Input),
        ("test.editor.authored.port.out", PortDirection::Output),
    ]
    .into_iter()
    .enumerate()
    .map(|(order, (key, direction))| {
        let mut port = port(key, direction, FLOW);
        port.capacity = PortCapacity::Multi;
        port.order = order as i32;
        port
    })
    .collect()
}

fn property(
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

/// States and containers stand at the top level. A machine's region holds steps
/// and inner containers, a sequence's holds steps in order, an inner container's
/// holds steps. A transition's trigger has only choices, so it starts diagnosed.
fn schema() -> GraphSchema {
    let holder = |key: &str, title: &str, parents: &[&str], ordered: bool| {
        let mut node = kind(key, title, flow_ports(), Vec::new());
        node.semantic_parents = parents
            .iter()
            .map(|parent| descriptor(parent).unwrap())
            .collect();
        node.ordered_children = ordered;
        node
    };
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: vec![EdgeKindDescriptor {
            reference: descriptor(TRANSITION).unwrap(),
            display_name: "Transition".to_string(),
            properties: vec![
                property(WEIGHT, "Weight", Some(GraphValue::F64(0.5)), Vec::new()),
                property(
                    OFFSET,
                    "Offset",
                    Some(GraphValue::Vec2([1.0, 2.0])),
                    Vec::new(),
                ),
                property(
                    DELAYS,
                    "Delays",
                    Some(GraphValue::List(GraphListValue {
                        element_type: descriptor("test.editor.authored.type.field").unwrap(),
                        values: vec![GraphValue::F64(1.0)],
                    })),
                    Vec::new(),
                ),
                property(
                    TRIGGER,
                    "Trigger",
                    None,
                    vec![choice(ON_ENTER, "On Enter"), choice(ON_EXIT, "On Exit")],
                ),
            ],
            port_types: Vec::new(),
        }],
        nodes: vec![
            holder(STATE, "State", &[], false),
            holder(MACHINE, "Machine", &[], false),
            holder(SEQUENCE, "Sequence", &[], true),
            holder(INNER, "Inner", &[MACHINE], false),
            holder(STEP, "Step", &[MACHINE, SEQUENCE, INNER], false),
        ],
        templates: vec![GraphTemplate {
            reference: descriptor(TEMPLATE).unwrap(),
            display_name: "States".to_string(),
            document: GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1),
            name_setting: None,
        }],
    }
}

/// A domain whose policy lets anything connect, a node to itself included.
#[derive(Debug)]
struct AllowsAnything;

impl GraphSchemaHooks for AllowsAnything {
    fn connections(
        &self,
        _graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, String> {
        Ok(vec![ConnectionDecision::Allowed; proposals.len()])
    }

    fn validate(
        &self,
        _domain: &str,
        _graph: &GraphDocument,
    ) -> Result<Vec<GraphDiagnostic>, String> {
        Ok(Vec::new())
    }
}

fn created_with(
    hooks: Option<Box<dyn GraphSchemaHooks + Send>>,
) -> (tempfile::TempDir, EditorSession) {
    created_from(schema(), hooks)
}

fn created_from(
    schema: GraphSchema,
    hooks: Option<Box<dyn GraphSchemaHooks + Send>>,
) -> (tempfile::TempDir, EditorSession) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.replace_graph_schemas(vec![schema], hooks);
    let created = session.create_and_select_asset(AssetCreation::Graph(TEMPLATE));
    assert!(created.is_success(), "{}", created.message);
    (temp, session)
}

fn created() -> (tempfile::TempDir, EditorSession) {
    created_with(None)
}

fn document(session: &EditorSession) -> GraphDocument {
    session.graph_snapshot().unwrap().document
}

fn saved(session: &EditorSession) -> GraphDocument {
    let path = session.graph_snapshot().unwrap().source_path;
    GraphSourceDocument::parse(&std::fs::read(path).unwrap())
        .unwrap()
        .into_graph()
}

fn end(node: &GraphNode, direction: PortDirection) -> String {
    node.ports
        .iter()
        .find(|port| port.direction == direction)
        .unwrap()
        .id
        .to_string()
}

fn connect(session: &mut EditorSession, from: &GraphNode, to: &GraphNode) -> EdgeId {
    let (connected, outcome) = session.connect_graph_ports(
        &end(from, PortDirection::Output),
        &end(to, PortDirection::Input),
    );
    assert!(connected.is_success(), "{}", connected.message);
    outcome
        .unwrap()
        .created
        .into_iter()
        .find_map(|element| match element {
            GraphElementId::Edge(id) => Some(id),
            _ => None,
        })
        .unwrap()
}

fn enter(session: &mut EditorSession, node: &GraphNode) {
    let entered = session.enter_graph_region(&node.id.to_string());
    assert!(entered.is_success(), "{}", entered.message);
}

fn region(session: &EditorSession) -> Vec<NodeId> {
    session.graph_snapshot().unwrap().view.region
}

fn key(text: &str) -> DescriptorKey {
    DescriptorKey::new(text).unwrap()
}

fn edge_value(session: &EditorSession, edge: EdgeId, property: &str) -> GraphValue {
    document(session)
        .edges
        .iter()
        .find(|candidate| candidate.id == edge)
        .unwrap()
        .properties[&key(property)]
        .clone()
}

fn missing(session: &EditorSession, edge: EdgeId) -> Vec<String> {
    session
        .graph_snapshot()
        .unwrap()
        .diagnostics
        .iter()
        .filter(|diagnostic| {
            diagnostic.code == "graph.required_property"
                && diagnostic.element == Some(GraphElementId::Edge(edge))
        })
        .map(|diagnostic| diagnostic.property.as_ref().unwrap().key.to_string())
        .collect()
}

fn child_ids(graph: &GraphDocument, parent: NodeId) -> Vec<NodeId> {
    graph
        .children(Some(parent))
        .iter()
        .map(|child| child.id)
        .collect()
}

#[test]
fn each_transition_between_two_states_stays_its_own() {
    let (_temp, mut session) = created();
    let a = created_node(&mut session, STATE);
    let b = created_node(&mut session, STATE);

    let first = connect(&mut session, &a, &b);
    let second = connect(&mut session, &a, &b);
    let back = connect(&mut session, &b, &a);

    assert_eq!(document(&session).edges.len(), 3);
    for edge in [first, second, back] {
        let selected = session.select_graph_element_by_id("edge", &edge.to_string(), false);
        assert!(selected.is_success(), "{}", selected.message);
        assert_eq!(
            session.graph_snapshot().unwrap().view.selection,
            BTreeSet::from([GraphElementId::Edge(edge)])
        );
    }
    assert_eq!(saved(&session), document(&session));

    assert!(session.undo().is_success());
    assert!(session.undo().is_success());
    let edges: Vec<_> = document(&session)
        .edges
        .iter()
        .map(|edge| edge.id)
        .collect();
    assert_eq!(edges, [first]);
    assert!(session.redo().is_success());
    assert!(
        document(&session)
            .edges
            .iter()
            .any(|edge| edge.id == second)
    );
}

#[test]
fn a_transition_to_itself_is_the_policys_to_allow() {
    let (_temp, mut session) = created();
    let state = created_node(&mut session, STATE);
    let (from, to) = (
        end(&state, PortDirection::Output),
        end(&state, PortDirection::Input),
    );
    assert!(!session.graph_ports_can_connect(&from, &to));
    let (refused, _) = session.connect_graph_ports(&from, &to);
    assert!(!refused.is_success());
    assert!(refused.message.contains("itself"), "{}", refused.message);
    assert!(document(&session).edges.is_empty());

    let (_temp, mut session) = created_with(Some(Box::new(AllowsAnything)));
    let state = created_node(&mut session, STATE);
    let edge = connect(&mut session, &state, &state);
    let authored = document(&session);
    assert_eq!(authored.edges[0].id, edge);
    assert_eq!(authored.edges[0].from.node, authored.edges[0].to.node);
    assert_eq!(saved(&session), authored);
    assert!(session.undo().is_success());
    assert!(document(&session).edges.is_empty());
    assert!(session.redo().is_success());
    assert_eq!(document(&session), authored);
}

#[test]
fn an_edge_edits_the_properties_its_schema_declares() {
    let (_temp, mut session) = created();
    let a = created_node(&mut session, STATE);
    let b = created_node(&mut session, STATE);
    let edge = connect(&mut session, &a, &b);
    let id = edge.to_string();
    assert_eq!(edge_value(&session, edge, WEIGHT), GraphValue::F64(0.5));
    assert_eq!(missing(&session, edge), [TRIGGER]);

    let (edited, _) = session.set_graph_edge_property_by_text(&id, WEIGHT, "0.75");
    assert!(edited.is_success(), "{}", edited.message);
    assert_eq!(edge_value(&session, edge, WEIGHT), GraphValue::F64(0.75));
    let (invalid, _) = session.set_graph_edge_property_by_text(&id, WEIGHT, "loud");
    assert!(!invalid.is_success());
    assert_eq!(edge_value(&session, edge, WEIGHT), GraphValue::F64(0.75));
    let (undeclared, _) =
        session.set_graph_edge_property_by_text(&id, "test.editor.authored.property.no", "1");
    assert!(!undeclared.is_success());

    let (component, _) = session.set_graph_edge_property_component_by_text(&id, OFFSET, 1, "9");
    assert!(component.is_success(), "{}", component.message);
    assert_eq!(
        edge_value(&session, edge, OFFSET),
        GraphValue::Vec2([1.0, 9.0])
    );

    let options = |session: &EditorSession| {
        session
            .graph_edge_property_options(&id, TRIGGER)
            .into_iter()
            .map(|option| (option.value, option.selected))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        options(&session),
        [(ON_ENTER.to_string(), false), (ON_EXIT.to_string(), false)]
    );
    let (chosen, _) = session.set_graph_edge_property_by_text(&id, TRIGGER, ON_EXIT);
    assert!(chosen.is_success(), "{}", chosen.message);
    assert_eq!(
        options(&session),
        [(ON_ENTER.to_string(), false), (ON_EXIT.to_string(), true)]
    );
    assert!(missing(&session, edge).is_empty());

    let (inserted, _) = session.edit_graph_edge_list(&id, DELAYS, ComponentArrayOp::Insert);
    assert!(inserted.is_success(), "{}", inserted.message);
    let (element, _) = session.set_graph_edge_list_element_by_text(&id, DELAYS, 1, &[], None, "4");
    assert!(element.is_success(), "{}", element.message);
    let GraphValue::List(delays) = edge_value(&session, edge, DELAYS) else {
        panic!("the delays stay a list");
    };
    assert_eq!(delays.values, [GraphValue::F64(1.0), GraphValue::F64(4.0)]);
    let authored = document(&session);
    assert_eq!(saved(&session), authored);

    assert!(session.undo().is_success());
    assert!(session.undo().is_success());
    assert!(session.undo().is_success());
    assert_eq!(missing(&session, edge), [TRIGGER]);
    assert!(session.redo().is_success());
    assert!(missing(&session, edge).is_empty());
    assert!(session.redo().is_success());
    assert!(session.redo().is_success());
    assert_eq!(document(&session), authored);

    let (deleted, _) = session.disconnect_graph_edge(&id);
    assert!(deleted.is_success(), "{}", deleted.message);
    let (gone, _) = session.set_graph_edge_property_by_text(&id, WEIGHT, "1");
    assert!(!gone.is_success());
}

#[test]
fn a_node_is_created_inside_the_region_the_view_stands_in() {
    let (_temp, mut session) = created();
    let palette = |session: &EditorSession| {
        session
            .graph_node_create_options()
            .into_iter()
            .map(|option| option.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(palette(&session), [STATE, MACHINE, SEQUENCE]);
    let (refused, _) = session.create_graph_node(STEP, 0.0, 0.0);
    assert!(!refused.is_success());

    let machine = created_node(&mut session, MACHINE);
    enter(&mut session, &machine);
    assert_eq!(palette(&session), [INNER, STEP]);
    let (refused, _) = session.create_graph_node(STATE, 0.0, 0.0);
    assert!(!refused.is_success());

    let step = created_node(&mut session, STEP);
    assert_eq!(step.parent, Some(machine.id));
    assert_eq!(step.order, None);
    let authored = document(&session);
    assert_eq!(saved(&session), authored);
    let shown = session.graph_snapshot().unwrap();
    let nodes: Vec<_> = shown
        .region_document()
        .nodes
        .iter()
        .map(|node| node.id)
        .collect();
    assert_eq!(nodes, [step.id]);

    assert!(session.undo().is_success());
    assert_eq!(document(&session).nodes.len(), 1);
    assert_eq!(region(&session), [machine.id]);
    assert!(session.redo().is_success());
    assert_eq!(document(&session), authored);
}

#[test]
fn a_view_steps_into_regions_one_at_a_time_and_walks_out_by_path() {
    let (_temp, mut session) = created();
    let state = created_node(&mut session, STATE);
    let machine = created_node(&mut session, MACHINE);
    assert!(!session.graph_node_holds_region(&state.id.to_string()));
    assert!(session.graph_node_holds_region(&machine.id.to_string()));
    assert!(
        !session
            .enter_graph_region(&state.id.to_string())
            .is_success()
    );
    assert_eq!(
        session.leave_graph_region().status,
        EditorCommandStatus::NoOp
    );

    enter(&mut session, &machine);
    let inner = created_node(&mut session, INNER);
    let beside = created_node(&mut session, STEP);
    assert!(
        !session
            .enter_graph_region(&machine.id.to_string())
            .is_success()
    );
    assert!(
        !session
            .enter_graph_region(&beside.id.to_string())
            .is_success()
    );
    enter(&mut session, &inner);
    assert_eq!(region(&session), [machine.id, inner.id]);

    assert!(!session.navigate_graph_region(3).is_success());
    assert_eq!(region(&session), [machine.id, inner.id]);
    assert!(session.leave_graph_region().is_success());
    assert_eq!(region(&session), [machine.id]);
    assert!(session.navigate_graph_region(0).is_success());
    assert!(region(&session).is_empty());
    assert!(
        !session
            .enter_graph_region(&inner.id.to_string())
            .is_success()
    );
}

#[test]
fn each_region_keeps_its_view_through_a_structural_undo() {
    let (_temp, mut session) = created();
    let machine = created_node(&mut session, MACHINE);
    assert!(session.set_graph_viewport([10.0, 20.0], 1.5).is_success());
    let top = GraphElementId::Node(machine.id);
    session.select_graph_element(Some(top), false);

    enter(&mut session, &machine);
    let fresh = session.graph_snapshot().unwrap().view;
    assert_eq!(fresh.pan, [0.0, 0.0]);
    assert_eq!(fresh.zoom, 1.0);
    assert!(fresh.selection.is_empty());

    assert!(session.set_graph_viewport([30.0, 40.0], 0.5).is_success());
    let step = created_node(&mut session, STEP);
    let _undone = created_node(&mut session, STEP);
    let inside = GraphElementId::Node(step.id);
    session.select_graph_element(Some(inside), false);
    assert!(session.undo().is_success());

    let view = session.graph_snapshot().unwrap().view;
    assert_eq!(view.region, [machine.id]);
    assert_eq!(view.pan, [30.0, 40.0]);
    assert_eq!(view.zoom, 0.5);
    assert_eq!(view.selection, BTreeSet::from([inside]));

    assert!(session.leave_graph_region().is_success());
    let view = session.graph_snapshot().unwrap().view;
    assert_eq!(view.pan, [10.0, 20.0]);
    assert_eq!(view.zoom, 1.5);
    assert_eq!(view.selection, BTreeSet::from([top]));

    enter(&mut session, &machine);
    let view = session.graph_snapshot().unwrap().view;
    assert_eq!(view.pan, [30.0, 40.0]);
    assert_eq!(view.selection, BTreeSet::from([inside]));
}

#[test]
fn an_undo_that_removes_the_viewed_region_falls_back_to_an_ancestor() {
    let (_temp, mut session) = created();
    let machine = created_node(&mut session, MACHINE);
    assert!(session.set_graph_viewport([10.0, 20.0], 1.5).is_success());
    enter(&mut session, &machine);
    let inner = created_node(&mut session, INNER);
    assert!(session.set_graph_viewport([30.0, 40.0], 0.5).is_success());
    enter(&mut session, &inner);
    assert!(session.set_graph_viewport([50.0, 60.0], 2.0).is_success());

    assert!(session.undo().is_success());
    let view = session.graph_snapshot().unwrap().view;
    assert_eq!(view.region, [machine.id]);
    assert_eq!(view.pan, [30.0, 40.0]);
    assert_eq!(view.zoom, 0.5);

    assert!(session.undo().is_success());
    let view = session.graph_snapshot().unwrap().view;
    assert!(view.region.is_empty());
    assert_eq!(view.pan, [10.0, 20.0]);
    assert!(session.graph_snapshot().unwrap().document.nodes.is_empty());

    assert!(session.redo().is_success());
    assert!(session.redo().is_success());
    assert!(region(&session).is_empty());
    enter(&mut session, &machine);
    enter(&mut session, &inner);
    assert_eq!(session.graph_snapshot().unwrap().view.pan, [50.0, 60.0]);
}

#[test]
fn an_edge_field_without_a_default_edits_from_its_blank_and_empties_back_to_unset() {
    const TARGET: &str = "test.editor.authored.property.target";
    const LABEL: &str = "test.editor.authored.property.label";
    const STAGES: &str = "test.editor.authored.property.stages";
    let nil = GraphValue::Asset(acacia_graph::GraphAssetValue {
        asset: acacia_core::AssetId::NIL,
        expected: None,
    });
    let mut blanks = schema();
    blanks.edges[0].properties = vec![
        PropertyDescriptor {
            blank: Some(nil.clone()),
            ..property(TARGET, "Target", None, Vec::new())
        },
        PropertyDescriptor {
            blank: Some(GraphValue::String(String::new())),
            ..property(LABEL, "Label", None, Vec::new())
        },
        PropertyDescriptor {
            blank: Some(GraphValue::List(GraphListValue {
                element_type: descriptor("test.editor.authored.type.field").unwrap(),
                values: Vec::new(),
            })),
            element: Some(GraphValue::F64(2.0)),
            ..property(STAGES, "Stages", None, Vec::new())
        },
    ];
    let (_temp, mut session) = created_from(blanks, None);
    let a = created_node(&mut session, STATE);
    let b = created_node(&mut session, STATE);
    let edge = connect(&mut session, &a, &b);
    let id = edge.to_string();
    let holds = |session: &EditorSession, property: &str| {
        document(session)
            .edges
            .iter()
            .find(|candidate| candidate.id == edge)
            .unwrap()
            .properties
            .contains_key(&key(property))
    };
    assert_eq!(missing(&session, edge), [TARGET, LABEL, STAGES]);

    let (typed, _) = session.set_graph_edge_property_by_text(&id, LABEL, "go");
    assert!(typed.is_success(), "{}", typed.message);
    assert_eq!(missing(&session, edge), [TARGET, STAGES]);
    let (emptied, _) = session.set_graph_edge_property_by_text(&id, LABEL, "");
    assert!(emptied.is_success(), "{}", emptied.message);
    assert!(!holds(&session, LABEL));

    let picked = acacia_core::AssetId::new().to_string();
    let (chosen, _) = session.set_graph_edge_property_by_text(&id, TARGET, &picked);
    assert!(chosen.is_success(), "{}", chosen.message);
    assert_eq!(missing(&session, edge), [LABEL, STAGES]);
    let (cleared, _) = session.set_graph_edge_property_by_text(&id, TARGET, "");
    assert!(cleared.is_success(), "{}", cleared.message);
    assert!(!holds(&session, TARGET));
    let (named_nothing, _) = session.set_graph_edge_property(edge, key(TARGET), Some(nil));
    assert!(named_nothing.is_success(), "{}", named_nothing.message);
    assert_eq!(missing(&session, edge), [TARGET, LABEL, STAGES]);

    let (first, _) = session.edit_graph_edge_list(&id, STAGES, ComponentArrayOp::Insert);
    assert!(first.is_success(), "{}", first.message);
    let GraphValue::List(stages) = edge_value(&session, edge, STAGES) else {
        panic!("the stages stay a list");
    };
    assert_eq!(stages.values, [GraphValue::F64(2.0)]);
}
