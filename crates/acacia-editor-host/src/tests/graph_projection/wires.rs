use super::*;
use acacia_graph::{
    EdgeKindDescriptor, GraphCapabilities, GraphEdge, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphSchema, GraphValue, NodeId, PortCapacity, PropertyDescriptor, descriptor,
};

fn node(position: [f32; 2]) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: descriptor("test.editor.state").unwrap(),
        kind_version: 1,
        position,
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: [PortDirection::Input, PortDirection::Output]
            .into_iter()
            .enumerate()
            .map(|(order, direction)| GraphPort {
                id: PortId::new(),
                definition: descriptor("test.editor.port").unwrap(),
                direction,
                data_type: descriptor("test.editor.flow").unwrap(),
                capacity: PortCapacity::Multi,
                default_value: None,
                order: order as i32,
                extensions: Default::default(),
            })
            .collect(),
        extensions: Default::default(),
    }
}

fn transition(from: &GraphNode, to: &GraphNode) -> GraphEdge {
    let end = |node: &GraphNode, index: usize| GraphEndpoint {
        node: node.id,
        port: Some(node.ports[index].id),
    };
    GraphEdge {
        id: acacia_graph::EdgeId::new(),
        kind: descriptor("test.editor.transition").unwrap(),
        from: end(from, 1),
        to: end(to, 0),
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    }
}

fn graph(nodes: Vec<GraphNode>, edges: Vec<GraphEdge>) -> GraphDocument {
    let mut graph =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.states").unwrap(), 1);
    graph.nodes = nodes;
    graph.edges = edges;
    graph
}

fn midpoint(wire: &GraphWireProjection) -> [f32; 2] {
    cubic_point(wire.start, wire.control_a, wire.control_b, wire.end, 0.5)
}

#[test]
fn parallel_wires_fan_apart_and_each_takes_its_own_press() {
    let (a, b) = (node([0.0, 0.0]), node([600.0, 0.0]));
    let edges = vec![transition(&a, &b), transition(&a, &b), transition(&a, &b)];
    let projection = GraphProjector::default()
        .project(&graph(vec![a, b], edges), &HashSet::new())
        .unwrap();
    let paths = projection
        .wires
        .iter()
        .map(|wire| wire.path.as_str())
        .collect::<HashSet<_>>();
    assert_eq!(paths.len(), 3);
    for wire in &projection.wires {
        let hit = graph_hit_at(&projection.element_rects, &projection.wires, midpoint(wire));
        assert_eq!((hit.kind, hit.id), ("edge", wire.id.to_string()));
    }
}

#[test]
fn a_lone_wire_keeps_the_plain_curve_a_drawn_wire_runs() {
    let (a, b) = (node([0.0, 0.0]), node([600.0, 0.0]));
    let edges = vec![transition(&a, &b)];
    let projection = GraphProjector::default()
        .project(&graph(vec![a, b], edges), &HashSet::new())
        .unwrap();
    let wire = &projection.wires[0];
    assert_eq!(wire.path, graph_wire_segment(wire.start, wire.end));
}

#[test]
fn a_wire_to_its_own_node_loops_above_it_and_takes_a_press_there() {
    let state = node([0.0, 300.0]);
    let id = state.id;
    let edges = vec![transition(&state, &state), transition(&state, &state)];
    let projection = GraphProjector::default()
        .project(&graph(vec![state], edges), &HashSet::new())
        .unwrap();
    let top = projection.element_rects[&GraphElementId::Node(id)].y;
    let mut heights = Vec::new();
    for wire in &projection.wires {
        let point = midpoint(wire);
        assert!(point[1] < top, "{point:?} stands below {top}");
        let hit = graph_hit_at(&projection.element_rects, &projection.wires, point);
        assert_eq!((hit.kind, hit.id), ("edge", wire.id.to_string()));
        heights.push(point[1]);
    }
    assert_ne!(heights[0], heights[1]);
}

#[test]
fn a_selected_edge_shows_the_fields_its_schema_declares_on_a_card_of_its_own() {
    let (a, b) = (node([0.0, 0.0]), node([600.0, 0.0]));
    let (chosen, other) = (transition(&a, &b), transition(&a, &b));
    let (id, other_id) = (chosen.id, other.id);
    let source = graph(vec![a, b], vec![chosen, other]);
    let schema = GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        domain: source.domain.clone(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: vec![EdgeKindDescriptor {
            reference: descriptor("test.editor.transition").unwrap(),
            display_name: "Transition".to_string(),
            properties: vec![PropertyDescriptor {
                reference: descriptor("test.editor.weight").unwrap(),
                display_name: "Weight".to_string(),
                value_type: descriptor("test.editor.field").unwrap(),
                default_value: Some(GraphValue::F64(0.5)),
                required: false,
                choices: Vec::new(),
                blank: None,
                element: None,
                choice_source: None,
            }],
            port_types: Vec::new(),
        }],
        nodes: Vec::new(),
        templates: Vec::new(),
    };
    let projector = GraphProjector::new(Some(&schema));

    let bare = projector.project(&source, &HashSet::new()).unwrap();
    assert!(bare.edge_panels.is_empty());
    assert!(bare.properties.iter().all(|row| row.owner != id.uuid()));

    let selected = HashSet::from([GraphElementId::Edge(id)]);
    let projection = projector.project(&source, &selected).unwrap();
    let [card] = projection.edge_panels.as_slice() else {
        panic!("one selected edge shows one card");
    };
    assert_eq!(card.id, id);
    assert_eq!(card.title, "Transition");
    let rows = &projection.properties[card.prop_start..card.prop_start + card.prop_count];
    let [row] = rows else {
        panic!("the edge declares one field");
    };
    assert_eq!(row.owner, id.uuid());
    assert_eq!(row.owner_id(), id.to_string());
    assert_eq!((row.label.as_str(), row.control_kind), ("Weight", "slider"));
    assert_eq!(row.value, "0.5");
    assert!(row.y >= card.rect.y && row.y + 30.0 <= card.rect.y + card.rect.height);

    // Either wire's card leaves both wires free to take presses.
    for edge in [id, other_id] {
        let selected = HashSet::from([GraphElementId::Edge(edge)]);
        let projection = projector.project(&source, &selected).unwrap();
        let card = projection.edge_panels[0].rect;
        assert!(
            projection
                .wires
                .iter()
                .all(|wire| midpoint(wire)[1] < card.y)
        );
    }

    // An edge kind with nothing to edit shows no card.
    let plain = GraphProjector::default()
        .project(&source, &selected)
        .unwrap();
    assert!(plain.edge_panels.is_empty());
}

#[test]
fn an_ordered_child_shows_its_rank_and_a_child_without_order_does_not() {
    let parent = node([0.0, 0.0]);
    let child = |order, y| {
        let mut child = node([0.0, y]);
        child.parent = Some(parent.id);
        child.order = order;
        child
    };
    let (first, second, loose) = (
        child(Some(5), 0.0),
        child(Some(9), 200.0),
        child(None, 400.0),
    );
    let (first_id, second_id, loose_id) = (first.id, second.id, loose.id);
    let source = graph(vec![parent, second, first, loose], Vec::new());
    let projection = GraphProjector::default()
        .project(&source, &HashSet::new())
        .unwrap();
    let title = |id: NodeId| {
        projection
            .nodes
            .iter()
            .find(|node| node.id == id)
            .unwrap()
            .title
            .clone()
    };
    assert!(title(first_id).starts_with("1. "), "{}", title(first_id));
    assert!(title(second_id).starts_with("2. "), "{}", title(second_id));
    assert!(!title(loose_id).contains(". "), "{}", title(loose_id));
}
