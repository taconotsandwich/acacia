//! States, transitions and nested regions authored with the panel's own gestures,
//! in a small domain of states and containers.

use acacia_graph_editor::graph_surface::GraphSurfaceState;
use std::collections::BTreeMap;

use acacia_editor::session::{GraphConnectionProposal, GraphSchemaHooks};
use acacia_graph::{
    ConnectionDecision, DynamicPortPolicy, EdgeId, EdgeKindDescriptor, GraphCapabilities,
    GraphDiagnostic, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId, GraphNode,
    GraphPort, GraphSchema, GraphSourceDocument, GraphValue, NodeCapabilities, NodeId,
    NodeKindDescriptor, PortCapacity, PortDescriptor, PortDirection, PortFlags, PortId,
    PortOrientation, PropertyDescriptor, descriptor,
};
use acacia_window::WindowInputFrames;

use super::editing::type_at;
use super::*;

const DOMAIN: &str = "test.editor.authored";
const FLOW: &str = "test.editor.authored.type.flow";
const IN: &str = "test.editor.authored.port.in";
const OUT: &str = "test.editor.authored.port.out";
const TRANSITION: &str = "test.editor.authored.edge.transition";
const STATE: &str = "test.editor.authored.node.state";
const MACHINE: &str = "test.editor.authored.node.machine";
const SEQUENCE: &str = "test.editor.authored.node.sequence";
const INNER: &str = "test.editor.authored.node.inner";
const STEP: &str = "test.editor.authored.node.step";
const WEIGHT: &str = "test.editor.authored.property.weight";

fn kind(key: &str, title: &str, parents: &[&str], ordered: bool) -> NodeKindDescriptor {
    let port = |key: &str, direction, order| PortDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: "".to_string(),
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
            port(IN, PortDirection::Input, 0),
            port(OUT, PortDirection::Output, 1),
        ],
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: parents
            .iter()
            .map(|parent| descriptor(parent).unwrap())
            .collect(),
        view_key: None,
        instance_kind: None,
        ordered_children: ordered,
    }
}

fn schema() -> GraphSchema {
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
            properties: vec![PropertyDescriptor {
                reference: descriptor(WEIGHT).unwrap(),
                display_name: "Weight".to_string(),
                value_type: descriptor("test.editor.authored.type.field").unwrap(),
                default_value: Some(GraphValue::F64(0.5)),
                required: false,
                choices: Vec::new(),
                blank: None,
                element: None,
                choice_source: None,
            }],
            port_types: Vec::new(),
        }],
        nodes: vec![
            kind(STATE, "State", &[], false),
            kind(MACHINE, "Machine", &[], false),
            kind(SEQUENCE, "Sequence", &[], true),
            kind(INNER, "Inner", &[MACHINE], false),
            kind(STEP, "Step", &[MACHINE, SEQUENCE, INNER], false),
        ],
        templates: Vec::new(),
    }
}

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

/// Two states at the top beside a machine holding a step and an inner container,
/// and a sequence holding three ranked steps.
struct Nodes {
    a: NodeId,
    b: NodeId,
    machine: NodeId,
    sequence: NodeId,
    held: NodeId,
    inner: NodeId,
    steps: [NodeId; 3],
}

fn node(key: &str, position: [f32; 2], parent: Option<NodeId>, order: Option<i32>) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: descriptor(key).unwrap(),
        kind_version: 1,
        position,
        authored_size: None,
        parent,
        order,
        properties: Default::default(),
        ports: [(IN, PortDirection::Input), (OUT, PortDirection::Output)]
            .into_iter()
            .enumerate()
            .map(|(order, (definition, direction))| GraphPort {
                id: PortId::new(),
                definition: descriptor(definition).unwrap(),
                direction,
                data_type: descriptor(FLOW).unwrap(),
                capacity: PortCapacity::Multi,
                default_value: None,
                order: order as i32,
                extensions: Default::default(),
            })
            .collect(),
        extensions: Default::default(),
    }
}

struct HierarchyFixture {
    _temp: tempfile::TempDir,
    app: App,
    thread: SessionThread,
    entity: acacia_core::Entity,
    source: std::path::PathBuf,
    nodes: Nodes,
}

fn fixture(hooks: Option<Box<dyn GraphSchemaHooks + Send>>) -> HierarchyFixture {
    let a = node(STATE, [0.0, 0.0], None, None);
    let b = node(STATE, [420.0, 0.0], None, None);
    let machine = node(MACHINE, [0.0, 200.0], None, None);
    let sequence = node(SEQUENCE, [420.0, 200.0], None, None);
    let held = node(STEP, [0.0, 0.0], Some(machine.id), None);
    let inner = node(INNER, [420.0, 0.0], Some(machine.id), None);
    let steps = [0.0, 100.0, 200.0]
        .into_iter()
        .enumerate()
        .map(|(rank, y)| node(STEP, [0.0, y], Some(sequence.id), Some(rank as i32)))
        .collect::<Vec<_>>();
    let nodes = Nodes {
        a: a.id,
        b: b.id,
        machine: machine.id,
        sequence: sequence.id,
        held: held.id,
        inner: inner.id,
        steps: [steps[0].id, steps[1].id, steps[2].id],
    };
    let mut document = GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1);
    document.nodes = vec![a, b, machine, sequence, held, inner];
    document.nodes.extend(steps);
    let bytes = GraphSourceDocument::from_graph(document)
        .unwrap()
        .source_bytes()
        .to_vec();
    let (_temp, mut app, thread, entity, source) = project_fixture_source(&bytes);
    thread
        .handle()
        .command(move |session| session.replace_graph_schemas(vec![schema()], hooks))
        .unwrap();
    thread
        .handle()
        .with_services(|services| {
            services
                .domain::<GraphSurfaceState>()
                .set_snap_enabled(false)
        })
        .unwrap();
    run_until_idle(&mut app);
    HierarchyFixture {
        _temp,
        app,
        thread,
        entity,
        source,
        nodes,
    }
}

impl HierarchyFixture {
    fn graph(&self) -> GraphDocument {
        let state = self.thread.handle().read();
        state
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .document
            .clone()
    }

    fn region(&self) -> Vec<NodeId> {
        let state = self.thread.handle().read();
        state
            .snapshot
            .graph_editor
            .as_ref()
            .unwrap()
            .view
            .region
            .clone()
    }

    fn selection(&self) -> Vec<GraphElementId> {
        let state = self.thread.handle().read();
        let view = &state.snapshot.graph_editor.as_ref().unwrap().view;
        view.selection.iter().copied().collect()
    }

    fn center(&self, element: acacia_ui_api::UiElementId) -> [f32; 2] {
        let bounds = rect(&self.app, self.entity, element);
        [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0]
    }

    fn node_point(&self, node: NodeId) -> [f32; 2] {
        let element = item(
            &self.app,
            self.entity,
            "graph-items",
            &format!("node:{node}"),
            "graph-node",
        );
        let bounds = rect(&self.app, self.entity, element);
        [bounds[0] + bounds[2] / 2.0, bounds[1] + 12.0]
    }

    fn port_point(&self, node: NodeId, direction: PortDirection) -> [f32; 2] {
        let graph = self.graph();
        let node = graph.node(node).unwrap();
        let port = node.ports.iter().find(|port| port.direction == direction);
        self.center(item(
            &self.app,
            self.entity,
            "graph-items",
            &format!("port:{}", port.unwrap().id),
            "graph-port-dot",
        ))
    }

    fn double_click(&mut self, point: [f32; 2]) {
        click_at(&mut self.app, point);
        click_at(&mut self.app, point);
    }

    /// Point the view where every node of a region, laid out from the origin,
    /// stands on the canvas.
    fn look(&mut self, pan: [f32; 2]) {
        self.thread
            .handle()
            .command(move |session| session.set_graph_viewport(pan, 1.0))
            .unwrap();
        run_until_idle(&mut self.app);
    }

    fn enter(&mut self, node: NodeId) {
        let point = self.node_point(node);
        self.double_click(point);
        self.look([-200.0, -200.0]);
    }

    fn drag(&mut self, start: [f32; 2], end: [f32; 2]) {
        pointer_frame(&mut self.app, start, true);
        pointer_frame(&mut self.app, end, true);
        pointer_frame(&mut self.app, end, false);
        self.app
            .world
            .resource_mut::<WindowInputFrames>()
            .begin_frame();
        run_until_idle(&mut self.app);
    }

    fn visible(&self, element: &str) -> bool {
        let store = self.app.world.resource::<UiDocumentStore>();
        let document = store.get(self.entity).unwrap();
        let element = document.element_handle(element).unwrap();
        acacia_ui::presentation_visible(document, element).unwrap()
    }

    /// Where each wire crossing window column `x` takes a press, found through
    /// the same hit test a press runs.
    fn wire_points(&self, x: f32) -> BTreeMap<EdgeId, [f32; 2]> {
        let canvas = {
            let store = self.app.world.resource::<UiDocumentStore>();
            let document = store.get(self.entity).unwrap();
            rect(
                &self.app,
                self.entity,
                document.element_handle("graph-canvas").unwrap(),
            )
        };
        let view = {
            let state = self.thread.handle().read();
            state.snapshot.graph_editor.as_ref().unwrap().view.clone()
        };
        self.thread
            .handle()
            .with_services(move |services| {
                let surface = services.domain::<GraphSurfaceState>();
                let mut points = BTreeMap::new();
                for step in 0..canvas[3] as i32 {
                    let y = canvas[1] + step as f32;
                    let hit = surface.hit_at([
                        (x - canvas[0] - view.pan[0]) / view.zoom,
                        (y - canvas[1] - view.pan[1]) / view.zoom,
                    ]);
                    if hit.kind == "edge" {
                        points.entry(hit.id.parse().unwrap()).or_insert([x, y]);
                    }
                }
                points
            })
            .unwrap()
    }
}

fn finish(fixture: HierarchyFixture) {
    let HierarchyFixture {
        mut app, thread, ..
    } = fixture;
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn double_clicking_a_container_enters_it_and_the_crumbs_and_up_button_walk_back() {
    let mut fixture = fixture(None);
    let nodes = (fixture.nodes.machine, fixture.nodes.inner, fixture.nodes.a);
    let (machine, inner, state) = nodes;
    assert!(!fixture.visible("graph-crumbs"));
    assert!(!fixture.visible("graph-region-up"));

    // A plain state only stays selected.
    let point = fixture.node_point(state);
    fixture.double_click(point);
    assert!(fixture.region().is_empty());
    assert_eq!(fixture.selection(), [GraphElementId::Node(state)]);

    fixture.enter(machine);
    assert_eq!(fixture.region(), [machine]);
    assert!(fixture.visible("graph-crumbs"));
    assert!(fixture.visible("graph-region-up"));
    fixture.enter(inner);
    assert_eq!(fixture.region(), [machine, inner]);

    let crumb = |fixture: &HierarchyFixture, depth: &str| {
        fixture.center(item(
            &fixture.app,
            fixture.entity,
            "graph-crumbs",
            depth,
            "graph-crumb",
        ))
    };
    let point = crumb(&fixture, "1");
    click_at(&mut fixture.app, point);
    assert_eq!(fixture.region(), [machine]);

    fixture.enter(inner);
    let point = crumb(&fixture, "0");
    click_at(&mut fixture.app, point);
    assert!(fixture.region().is_empty());
    assert!(!fixture.visible("graph-crumbs"));

    fixture.enter(machine);
    let up = {
        let store = fixture.app.world.resource::<UiDocumentStore>();
        store
            .get(fixture.entity)
            .unwrap()
            .element_handle("graph-region-up")
            .unwrap()
    };
    let point = fixture.center(up);
    click_at(&mut fixture.app, point);
    assert!(fixture.region().is_empty());
    finish(fixture);
}

#[test]
fn a_port_drag_makes_each_transition_and_a_press_selects_and_edits_each_alone() {
    let mut fixture = fixture(None);
    let (a, b) = (fixture.nodes.a, fixture.nodes.b);
    let start = fixture.port_point(a, PortDirection::Output);
    let end = fixture.port_point(b, PortDirection::Input);
    fixture.drag(start, end);
    fixture.drag(start, end);
    let edges = fixture.graph().edges;
    assert_eq!(edges.len(), 2);
    assert!(edges.iter().all(|edge: &GraphEdge| {
        (edge.from.node, edge.to.node) == (a, b)
            && edge.properties[&descriptor(WEIGHT).unwrap().key] == GraphValue::F64(0.5)
    }));

    let points = fixture.wire_points((start[0] + end[0]) / 2.0);
    assert_eq!(points.len(), 2, "{points:?}");
    let (first, second) = (edges[0].id, edges[1].id);
    for edge in [first, second] {
        click_at(&mut fixture.app, points[&edge]);
        assert_eq!(fixture.selection(), [GraphElementId::Edge(edge)]);
    }

    click_at(&mut fixture.app, points[&first]);
    let key = format!("property:{first}:{WEIGHT}");
    let knob = item(
        &fixture.app,
        fixture.entity,
        "graph-items",
        &key,
        "graph-property-slider-knob",
    );
    let point = fixture.center(knob);
    click_at(&mut fixture.app, point);
    click_at(&mut fixture.app, point);
    let input = item(
        &fixture.app,
        fixture.entity,
        "graph-items",
        &key,
        "graph-property-slider-input",
    );
    let point = fixture.center(input);
    type_at(&mut fixture.app, point, "0.75");
    viewport::keys(&mut fixture.app, &[("Enter", true), ("Enter", false)]);
    let weight = |fixture: &HierarchyFixture, edge: EdgeId| {
        let graph = fixture.graph();
        let edge = graph.edges.iter().find(|candidate| candidate.id == edge);
        edge.unwrap().properties[&descriptor(WEIGHT).unwrap().key].clone()
    };
    assert_eq!(weight(&fixture, first), GraphValue::F64(0.75));
    assert_eq!(weight(&fixture, second), GraphValue::F64(0.5));
    let saved = GraphSourceDocument::parse(&std::fs::read(&fixture.source).unwrap())
        .unwrap()
        .into_graph();
    assert_eq!(saved, fixture.graph());

    assert!(
        fixture
            .thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut fixture.app);
    assert_eq!(weight(&fixture, first), GraphValue::F64(0.5));
    finish(fixture);
}

#[test]
fn a_port_drag_to_its_own_node_follows_the_domains_policy() {
    let mut refusing = fixture(None);
    let state = refusing.nodes.a;
    let start = refusing.port_point(state, PortDirection::Output);
    let end = refusing.port_point(state, PortDirection::Input);
    refusing.drag(start, end);
    assert!(refusing.graph().edges.is_empty());
    finish(refusing);

    let mut allowing = fixture(Some(Box::new(AllowsAnything)));
    allowing.look([-200.0, -100.0]);
    let state = allowing.nodes.a;
    let start = allowing.port_point(state, PortDirection::Output);
    let end = allowing.port_point(state, PortDirection::Input);
    allowing.drag(start, end);
    let edges = allowing.graph().edges;
    let [edge] = edges.as_slice() else {
        panic!("the policy allows the one transition");
    };
    assert_eq!(edge.from.node, edge.to.node);
    let GraphEndpoint { node, .. } = edge.from;
    assert_eq!(node, state);
    let points = allowing.wire_points(allowing.node_point(state)[0]);
    click_at(&mut allowing.app, points[&edge.id]);
    assert_eq!(allowing.selection(), [GraphElementId::Edge(edge.id)]);
    finish(allowing);
}

#[test]
fn a_node_made_with_the_palette_lands_in_the_region_the_view_stands_in() {
    let mut fixture = fixture(None);
    let machine = fixture.nodes.machine;
    let held = fixture.nodes.held;
    fixture.enter(machine);
    let before = fixture.graph().nodes.len();
    let blank = fixture.node_point(held);
    fixture.double_click([blank[0], blank[1] + 180.0]);
    viewport::keys(&mut fixture.app, &[("Enter", true), ("Enter", false)]);
    let graph = fixture.graph();
    assert_eq!(graph.nodes.len(), before + 1);
    let made = graph.nodes.last().unwrap();
    assert_eq!(made.parent, Some(machine));
    assert!(
        fixture
            .thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut fixture.app);
    assert_eq!(fixture.graph().nodes.len(), before);
    assert_eq!(fixture.region(), [machine]);
    finish(fixture);
}

#[test]
fn a_drag_reorders_ordered_children_in_one_undo_step() {
    let mut fixture = fixture(None);
    let sequence = fixture.nodes.sequence;
    let [first, second, third] = fixture.nodes.steps;
    fixture.enter(sequence);
    let order = |fixture: &HierarchyFixture| {
        let graph = fixture.graph();
        let children = graph.children(Some(sequence));
        children.iter().map(|child| child.id).collect::<Vec<_>>()
    };
    assert_eq!(order(&fixture), [first, second, third]);

    let start = fixture.node_point(third);
    fixture.drag(start, [start[0], start[1] - 150.0]);
    assert_eq!(order(&fixture), [first, third, second]);
    let title = |fixture: &HierarchyFixture, node: NodeId| {
        let row = item(
            &fixture.app,
            fixture.entity,
            "graph-items",
            &format!("node:{node}"),
            "graph-node-title",
        );
        let store = fixture.app.world.resource::<UiDocumentStore>();
        acacia_ui::presentation_text(store.get(fixture.entity).unwrap(), row)
            .unwrap()
            .to_string()
    };
    assert!(title(&fixture, third).starts_with("2. "));
    let saved = GraphSourceDocument::parse(&std::fs::read(&fixture.source).unwrap())
        .unwrap()
        .into_graph();
    assert_eq!(saved, fixture.graph());

    assert!(
        fixture
            .thread
            .handle()
            .command(|session| session.undo())
            .unwrap()
            .is_success()
    );
    run_until_idle(&mut fixture.app);
    assert_eq!(order(&fixture), [first, second, third]);
    finish(fixture);
}

#[test]
fn a_node_moves_into_a_container_by_a_drop_and_out_by_its_menu() {
    let mut fixture = fixture(None);
    let (machine, inner, held) = (
        fixture.nodes.machine,
        fixture.nodes.inner,
        fixture.nodes.held,
    );
    fixture.enter(machine);
    let parent = |fixture: &HierarchyFixture| fixture.graph().node(held).unwrap().parent;
    assert_eq!(parent(&fixture), Some(machine));

    let start = fixture.node_point(held);
    let end = fixture.node_point(inner);
    fixture.drag(start, end);
    assert_eq!(parent(&fixture), Some(inner));
    assert_eq!(fixture.region(), [machine]);

    fixture.enter(inner);
    let point = fixture.node_point(held);
    context_menus::open_context(&mut fixture.app, point);
    context_menus::context_command(&mut fixture.app, fixture.entity, "move-out");
    assert_eq!(parent(&fixture), Some(machine));
    finish(fixture);
}
