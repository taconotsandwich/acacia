//! States and nested regions on the surface: the presses, drags and menus the
//! panel script forwards, driven against a live session in a declared domain.

use acacia_core::Rect;

use crate::session::GraphEditing;
use acacia_core::{PortCapacity, PortDirection};
use acacia_editor::dock::controller::DockWindow;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor::state::ComponentArrayOp;
use acacia_graph::{
    DynamicPortPolicy, EdgeId, EdgeKindDescriptor, GraphCapabilities, GraphDocument, GraphElementId, GraphId,
    GraphListValue, GraphSchema, GraphTemplate, GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeId,
    NodeKindDescriptor, PortDescriptor, PortFlags, PortOrientation, PropertyChoice, PropertyDescriptor, descriptor,
};

use super::super::commands;
use super::super::gesture::{GraphGesture, GraphPress};
use super::super::{ContextAction, GraphPanel, GraphSurfaceState};

const DOMAIN: &str = "test.editor.authored";
const TEMPLATE: &str = "test.editor.authored.template.states";
const FLOW: &str = "test.editor.authored.type.flow";
const STATE: &str = "test.editor.authored.node.state";
const MACHINE: &str = "test.editor.authored.node.machine";
const SEQUENCE: &str = "test.editor.authored.node.sequence";
const INNER: &str = "test.editor.authored.node.inner";
const STEP: &str = "test.editor.authored.node.step";
const WEIGHT: &str = "test.editor.authored.property.weight";
const OFFSET: &str = "test.editor.authored.property.offset";
const DELAYS: &str = "test.editor.authored.property.delays";
const TRIGGER: &str = "test.editor.authored.property.trigger";
const ON_EXIT: &str = "test.editor.authored.trigger.exit";

fn kind(key: &str, title: &str, parents: &[&str], ordered: bool) -> NodeKindDescriptor {
    let port = |key: &str, direction, order| PortDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: key.to_string(),
        direction,
        data_type: descriptor(FLOW).unwrap(),
        capacity: PortCapacity::Multi,
        order,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    };
    NodeKindDescriptor {
        reference: descriptor(key).unwrap(),
        version: 1,
        title: title.to_string(),
        category: "States".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: vec![
            port("test.editor.authored.port.in", PortDirection::Input, 0),
            port("test.editor.authored.port.out", PortDirection::Output, 1),
        ],
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: parents.iter().map(|parent| descriptor(parent).unwrap()).collect(),
        view_key: None,
        instance_kind: None,
        ordered_children: ordered,
    }
}

fn schema() -> GraphSchema {
    let property = |key: &str, default_value, choices| PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: key.rsplit('.').next().unwrap().to_string(),
        value_type: descriptor("test.editor.authored.type.field").unwrap(),
        default_value,
        required: false,
        choices,
        blank: None,
        element: None,
        choice_source: None,
    };
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: vec![GraphTypeDescriptor {
            reference: descriptor(FLOW).unwrap(),
            display_name: "Flow".to_string(),
            color: None,
            variable_type: None,
        }],
        edges: vec![EdgeKindDescriptor {
            reference: descriptor("test.editor.authored.edge.transition").unwrap(),
            display_name: "Transition".to_string(),
            properties: vec![
                property(WEIGHT, Some(GraphValue::F64(0.5)), Vec::new()),
                property(OFFSET, Some(GraphValue::Vec2([1.0, 2.0])), Vec::new()),
                property(
                    DELAYS,
                    Some(GraphValue::List(GraphListValue {
                        element_type: descriptor("test.editor.authored.type.field").unwrap(),
                        values: vec![GraphValue::F64(1.0)],
                    })),
                    Vec::new(),
                ),
                property(
                    TRIGGER,
                    None,
                    vec![PropertyChoice {
                        value: descriptor(ON_EXIT).unwrap(),
                        display_name: "On Exit".to_string(),
                    }],
                ),
            ],
            port_types: Vec::new(),
        }],
        nodes: vec![
            kind(STATE, "State", &[], false),
            kind(MACHINE, "Machine", &[], false),
            kind(SEQUENCE, "Sequence", &[], true),
            kind(INNER, "Inner", &[MACHINE], false),
            kind(STEP, "Step", &[MACHINE, SEQUENCE, INNER], false),
        ],
        templates: vec![GraphTemplate {
            reference: descriptor(TEMPLATE).unwrap(),
            display_name: "States".to_string(),
            document: GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1),
            name_setting: None,
        }],
    }
}

fn opened() -> (EditorSession, tempfile::TempDir, GraphSurfaceState) {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("project"), None).unwrap();
    let replaced = session.graphs_mut().replace_graph_schemas(vec![schema()], None);
    assert!(replaced.is_success(), "{}", replaced.message);
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: TEMPLATE,
    });
    assert!(created.is_success(), "{}", created.message);
    let surface = GraphSurfaceState::new();
    surface.set_snap_enabled(false);
    (session, temp, surface)
}

fn created(session: &mut EditorSession, kind: &str, x: f32, y: f32) -> NodeId {
    let (made, outcome) = session.graphs_mut().create_graph_node(kind, x, y);
    assert!(made.is_success(), "{}", made.message);
    outcome
        .unwrap()
        .created
        .into_iter()
        .find_map(|element| match element {
            GraphElementId::Node(id) => Some(id),
            _ => None,
        })
        .unwrap()
}

fn enter(session: &mut EditorSession, node: NodeId) {
    let entered = session.graphs_mut().enter_graph_region(&node.to_string());
    assert!(entered.is_success(), "{}", entered.message);
}

fn parent(session: &EditorSession, node: NodeId) -> Option<NodeId> {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    snapshot.document.node(node).unwrap().parent
}

fn panel(session: &mut EditorSession, surface: &GraphSurfaceState) -> GraphPanel {
    surface.project_session(session).unwrap()
}

fn node_center(panel: &GraphPanel, node: NodeId) -> [f32; 2] {
    let rect = panel
        .projection
        .nodes
        .iter()
        .find(|projected| projected.id == node)
        .unwrap()
        .rect;
    center(rect)
}

fn center(rect: Rect) -> [f32; 2] {
    [rect.x + rect.width / 2.0, rect.y + rect.height / 2.0]
}

/// Press `node` at its center and release at `end`.
fn drag(session: &mut EditorSession, surface: &GraphSurfaceState, node: NodeId, end: [f32; 2]) -> bool {
    let start = node_center(&panel(session, surface), node);
    let mut gesture = GraphGesture::default();
    gesture.begin(session, surface, GraphPress::Node(node.to_string()), start, false);
    let end = gesture.finish(session, surface, end, false);
    end.command.unwrap().is_success()
}

fn transition(session: &mut EditorSession, from: NodeId, to: NodeId) -> EdgeId {
    let snapshot = session.graphs().graph_snapshot().unwrap();
    let port = |node: NodeId, direction| {
        let node = snapshot.document.node(node).unwrap();
        let port = node.ports.iter().find(|port| port.direction == direction);
        port.unwrap().id.to_string()
    };
    let (connected, outcome) = session
        .graphs_mut()
        .connect_graph_ports(&port(from, PortDirection::Output), &port(to, PortDirection::Input));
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

#[test]
fn a_node_dropped_on_a_container_moves_inside_it_in_one_undo_step() {
    let (mut session, _temp, surface) = opened();
    let machine = created(&mut session, MACHINE, 0.0, 0.0);
    enter(&mut session, machine);
    let step = created(&mut session, STEP, 0.0, 0.0);
    let inner = created(&mut session, INNER, 500.0, 0.0);
    let revision = session.graphs().graph_snapshot().unwrap().revision;

    let over = node_center(&panel(&mut session, &surface), inner);
    assert!(drag(&mut session, &surface, step, over));
    assert_eq!(parent(&session, step), Some(inner));
    assert_eq!(session.graphs().graph_snapshot().unwrap().revision, revision + 1);

    assert!(session.undo().is_success());
    assert_eq!(parent(&session, step), Some(machine));
}

#[test]
fn a_node_dropped_where_it_cannot_stand_only_moves() {
    let (mut session, _temp, surface) = opened();
    let state = created(&mut session, STATE, 0.0, 0.0);
    let machine = created(&mut session, MACHINE, 500.0, 0.0);
    let other = created(&mut session, STATE, 0.0, 400.0);

    for target in [machine, other] {
        let over = node_center(&panel(&mut session, &surface), target);
        assert!(drag(&mut session, &surface, state, over));
        assert_eq!(parent(&session, state), None);
        let snapshot = session.graphs().graph_snapshot().unwrap();
        assert_ne!(snapshot.document.node(state).unwrap().position, [0.0, 0.0]);
    }
}

#[test]
fn a_drag_inside_an_ordered_region_reorders_in_one_undo_step() {
    let (mut session, _temp, surface) = opened();
    let sequence = created(&mut session, SEQUENCE, 0.0, 0.0);
    enter(&mut session, sequence);
    let a = created(&mut session, STEP, 0.0, 0.0);
    let b = created(&mut session, STEP, 0.0, 300.0);
    let c = created(&mut session, STEP, 0.0, 600.0);
    let order = |session: &EditorSession| {
        let snapshot = session.graphs().graph_snapshot().unwrap();
        let children = snapshot.document.children(Some(sequence));
        children.iter().map(|child| child.id).collect::<Vec<_>>()
    };
    assert_eq!(order(&session), [a, b, c]);

    let start = node_center(&panel(&mut session, &surface), c);
    assert!(drag(&mut session, &surface, c, [start[0], start[1] - 450.0],));
    assert_eq!(order(&session), [a, c, b]);
    let title = |panel: &GraphPanel, node: NodeId| {
        let node = panel.projection.nodes.iter().find(|row| row.id == node);
        node.unwrap().title.clone()
    };
    let shown = panel(&mut session, &surface);
    assert!(title(&shown, c).starts_with("2. "), "{}", title(&shown, c));

    assert!(session.undo().is_success());
    assert_eq!(order(&session), [a, b, c]);
    let snapshot = session.graphs().graph_snapshot().unwrap();
    assert_eq!(snapshot.document.node(c).unwrap().position, [0.0, 600.0]);
}

#[test]
fn a_gesture_begun_in_another_region_is_discarded() {
    let (mut session, _temp, surface) = opened();
    let machine = created(&mut session, MACHINE, 0.0, 0.0);
    enter(&mut session, machine);
    let step = created(&mut session, STEP, 100.0, 100.0);
    let start = node_center(&panel(&mut session, &surface), step);
    let before = session.graphs().graph_snapshot().unwrap().document;
    let mut gesture = GraphGesture::default();
    gesture.begin(&session, &surface, GraphPress::Node(step.to_string()), start, false);
    assert!(session.graphs_mut().leave_graph_region().is_success());
    let end = gesture.finish(&mut session, &surface, [start[0] + 80.0, start[1] + 80.0], false);
    assert!(end.command.is_none());
    assert_eq!(session.graphs().graph_snapshot().unwrap().document, before);
}

#[test]
fn a_release_reports_a_node_click_only_where_it_was_pressed() {
    let (mut session, _temp, surface) = opened();
    let state = created(&mut session, STATE, 0.0, 0.0);
    let start = node_center(&panel(&mut session, &surface), state);
    let press = GraphPress::Node(state.to_string());
    let mut gesture = GraphGesture::default();

    gesture.begin(&session, &surface, press.clone(), start, false);
    let end = gesture.finish(&mut session, &surface, start, false);
    assert_eq!(end.node_click, Some(state.to_string()));

    gesture.begin(&session, &surface, press, start, false);
    let end = gesture.finish(&mut session, &surface, [start[0] + 40.0, start[1]], false);
    assert_eq!(end.node_click, None);
}

#[test]
fn the_breadcrumbs_show_the_path_the_view_stands_on() {
    let (mut session, _temp, surface) = opened();
    let trail = |session: &mut EditorSession| {
        let shown = panel(session, &surface);
        shown
            .breadcrumbs
            .iter()
            .map(|crumb| (crumb.label.clone(), crumb.current))
            .collect::<Vec<_>>()
    };
    let top = trail(&mut session);
    let [(root, true)] = top.as_slice() else {
        panic!("the top level shows one crumb, the current one");
    };
    let root = root.clone();

    let machine = created(&mut session, MACHINE, 0.0, 0.0);
    enter(&mut session, machine);
    let inner = created(&mut session, INNER, 0.0, 0.0);
    enter(&mut session, inner);
    assert_eq!(
        trail(&mut session),
        [
            (root.clone(), false),
            ("Machine".to_string(), false),
            ("Inner".to_string(), true),
        ]
    );
    assert!(session.graphs_mut().navigate_graph_region(1).is_success());
    assert_eq!(
        trail(&mut session),
        [(root.clone(), false), ("Machine".to_string(), true)]
    );
    // An undo that removes the region takes the crumbs back with the view.
    assert!(session.graphs_mut().navigate_graph_region(0).is_success());
    enter(&mut session, machine);
    enter(&mut session, inner);
    assert!(session.undo().is_success());
    assert_eq!(trail(&mut session), [(root, false), ("Machine".to_string(), true)]);
}

#[test]
fn a_press_on_an_edges_card_stays_on_the_edge() {
    let (mut session, _temp, surface) = opened();
    let a = created(&mut session, STATE, 0.0, 0.0);
    let b = created(&mut session, STATE, 600.0, 0.0);
    let edge = transition(&mut session, a, b);
    let shown = panel(&mut session, &surface);
    assert!(shown.projection.edge_panels.is_empty());

    let selected = session
        .graphs_mut()
        .select_graph_element_by_id("edge", &edge.to_string(), false);
    assert!(selected.is_success(), "{}", selected.message);
    let shown = panel(&mut session, &surface);
    let card = shown.projection.edge_panels[0].rect;
    let hit = surface.hit_at(center(card));
    assert_eq!((hit.kind, hit.id), ("edge", edge.to_string()));
}

#[test]
fn the_shared_field_commands_reach_an_edge_by_its_id() {
    let (mut session, _temp, _surface) = opened();
    let a = created(&mut session, STATE, 0.0, 0.0);
    let b = created(&mut session, STATE, 600.0, 0.0);
    let edge = transition(&mut session, a, b);
    let id = edge.to_string();
    let value = |session: &EditorSession, property: &str| {
        let snapshot = session.graphs().graph_snapshot().unwrap();
        let edge = snapshot.document.edges.iter().find(|e| e.id == edge);
        edge.unwrap().properties[&descriptor(property).unwrap().key].clone()
    };

    let whole = commands::commit_property(&mut session, &id, WEIGHT, -1, "0.75");
    assert!(whole.is_success(), "{}", whole.message);
    assert_eq!(value(&session, WEIGHT), GraphValue::F64(0.75));
    let component = commands::commit_property(&mut session, &id, OFFSET, 1, "8");
    assert!(component.is_success(), "{}", component.message);
    assert_eq!(value(&session, OFFSET), GraphValue::Vec2([1.0, 8.0]));
    let list = commands::edit_list(&mut session, &id, DELAYS, ComponentArrayOp::Insert);
    assert!(list.is_success(), "{}", list.message);
    let GraphValue::List(delays) = value(&session, DELAYS) else {
        panic!("the delays stay a list");
    };
    assert_eq!(delays.values.len(), 2);
}

#[test]
fn an_edges_enum_menu_commits_to_the_edge_and_goes_stale_with_the_region() {
    let (mut session, _temp, surface) = opened();
    let machine = created(&mut session, MACHINE, 0.0, 0.0);
    enter(&mut session, machine);
    let a = created(&mut session, STEP, 0.0, 0.0);
    let b = created(&mut session, STEP, 600.0, 0.0);
    let edge = transition(&mut session, a, b);
    let id = edge.to_string();
    let window = DockWindow::Main;

    surface.open_enum(&session, &window, &id, TRIGGER, [0.0, 0.0]);
    let view = surface.menu_view(&window);
    assert!(view.enum_open);
    assert_eq!(view.enum_options[0].value, ON_EXIT);
    assert!(session.graphs_mut().leave_graph_region().is_success());
    let stale = surface.choose_enum(&mut session, &window, Some(ON_EXIT));
    assert!(!stale.is_success());

    enter(&mut session, machine);
    surface.open_enum(&session, &window, &id, TRIGGER, [0.0, 0.0]);
    let chosen = surface.choose_enum(&mut session, &window, Some(ON_EXIT));
    assert!(chosen.is_success(), "{}", chosen.message);
    let snapshot = session.graphs().graph_snapshot().unwrap();
    let edge = snapshot.document.edges.iter().find(|e| e.id == edge);
    assert_eq!(
        edge.unwrap().properties[&descriptor(TRIGGER).unwrap().key],
        GraphValue::Enum(descriptor(ON_EXIT).unwrap().key)
    );
}

#[test]
fn the_context_menu_moves_a_node_out_and_goes_stale_with_the_region() {
    let (mut session, _temp, surface) = opened();
    let machine = created(&mut session, MACHINE, 0.0, 0.0);
    enter(&mut session, machine);
    let inner = created(&mut session, INNER, 0.0, 0.0);
    enter(&mut session, inner);
    let step = created(&mut session, STEP, 0.0, 0.0);
    let window = DockWindow::Main;

    let point = node_center(&panel(&mut session, &surface), step);
    let (kind, _) = surface.open_context(&mut session, &window, point);
    assert_eq!(kind, "node");
    assert!(session.graphs_mut().leave_graph_region().is_success());
    let stale = surface.context_command(&mut session, &window, ContextAction::MoveOut);
    assert!(!stale.is_success());
    assert_eq!(parent(&session, step), Some(inner));

    enter(&mut session, inner);
    let point = node_center(&panel(&mut session, &surface), step);
    surface.open_context(&mut session, &window, point);
    let moved = surface.context_command(&mut session, &window, ContextAction::MoveOut);
    assert!(moved.is_success(), "{}", moved.message);
    assert_eq!(parent(&session, step), Some(machine));
    assert!(session.undo().is_success());
    assert_eq!(parent(&session, step), Some(inner));
}
