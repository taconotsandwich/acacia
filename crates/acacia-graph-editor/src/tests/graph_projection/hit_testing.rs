use super::*;

#[test]
fn graph_hit_at_orders_port_over_node_over_wire_and_reports_empty() {
    let graph = rich_graph();
    let projection = GraphProjector::default().project(&graph, &HashSet::new());
    let mut rects = projection.element_rects.clone();
    let wires = projection.wires.clone();

    // Empty space far from every rect and wire.
    let empty = graph_hit_at(&rects, &wires, [-10_000.0, -10_000.0]);
    assert_eq!(empty.kind, "");
    assert_eq!(empty.id, "");

    // A wire midpoint hits the edge when nothing else covers it.
    let wire = &wires[0];
    let tangent = ((wire.end[0] - wire.start[0]).abs() * 0.5).clamp(48.0, 180.0);
    let midpoint = cubic_point(
        wire.start,
        [wire.start[0] + tangent, wire.start[1]],
        [wire.end[0] - tangent, wire.end[1]],
        wire.end,
        0.5,
    );
    let edge_hit = graph_hit_at(&rects, &wires, midpoint);
    assert_eq!(edge_hit.kind, "edge");
    assert_eq!(edge_hit.id, wire.id.to_string());

    // A node rect covering that same midpoint outranks the wire behind it.
    let node_id = graph.nodes[0].id;
    rects.insert(
        GraphElementId::Node(node_id),
        Rect {
            x: midpoint[0] - 20.0,
            y: midpoint[1] - 20.0,
            width: 40.0,
            height: 40.0,
        },
    );
    let node_hit = graph_hit_at(&rects, &wires, midpoint);
    assert_eq!(node_hit.kind, "node");
    assert_eq!(node_hit.id, node_id.to_string());

    // A port rect at the same point outranks the node it straddles.
    let port_id = graph.nodes[0].ports[0].id;
    rects.insert(
        GraphElementId::Port(port_id),
        Rect {
            x: midpoint[0] - 6.0,
            y: midpoint[1] - 6.0,
            width: 12.0,
            height: 12.0,
        },
    );
    let port_hit = graph_hit_at(&rects, &wires, midpoint);
    assert_eq!(port_hit.kind, "port");
    assert_eq!(port_hit.id, port_id.to_string());
}

#[test]
fn graph_hit_at_treats_rect_edges_as_inside() {
    let node_id = rich_graph().nodes[0].id;
    let mut rects = BTreeMap::new();
    rects.insert(
        GraphElementId::Node(node_id),
        Rect {
            x: 100.0,
            y: 100.0,
            width: 40.0,
            height: 20.0,
        },
    );
    let wires: Vec<GraphWireProjection> = Vec::new();

    // Both corners are inclusive; a hair past the far corner is outside.
    assert_eq!(graph_hit_at(&rects, &wires, [100.0, 100.0]).kind, "node");
    assert_eq!(graph_hit_at(&rects, &wires, [140.0, 120.0]).kind, "node");
    assert_eq!(graph_hit_at(&rects, &wires, [140.01, 120.0]).kind, "");
}

#[test]
fn graph_hit_at_falls_through_to_group_then_note() {
    let graph = rich_graph();
    let group_id = graph.groups[0].id;
    let note_id = graph.notes[0].id;
    let wires: Vec<GraphWireProjection> = Vec::new();

    // A bare group rect classifies as a group.
    let mut rects = BTreeMap::new();
    rects.insert(
        GraphElementId::Group(group_id),
        Rect {
            x: 0.0,
            y: 0.0,
            width: 100.0,
            height: 100.0,
        },
    );
    let group_hit = graph_hit_at(&rects, &wires, [50.0, 50.0]);
    assert_eq!(group_hit.kind, "group");
    assert_eq!(group_hit.id, group_id.to_string());

    // A note away from the group classifies as a note.
    rects.insert(
        GraphElementId::Note(note_id),
        Rect {
            x: 200.0,
            y: 200.0,
            width: 20.0,
            height: 20.0,
        },
    );
    let note_hit = graph_hit_at(&rects, &wires, [205.0, 205.0]);
    assert_eq!(note_hit.kind, "note");
    assert_eq!(note_hit.id, note_id.to_string());
}

#[test]
fn graph_hit_at_resolves_overlapping_nodes_to_topmost() {
    use uuid::Uuid;

    // Two nodes covering a shared point. The greater id is pushed last to
    // the Slint model and painted on top, so a click in the overlap must
    // land on it -- not on the smaller-id node buried underneath. Ids are
    // pinned so `front > behind` is guaranteed regardless of `NodeId::new`.
    let behind = NodeId::from_uuid(Uuid::from_u128(1));
    let front = NodeId::from_uuid(Uuid::from_u128(2));
    assert!(front > behind, "front must sort after behind");

    let overlap = Rect {
        x: 100.0,
        y: 100.0,
        width: 60.0,
        height: 40.0,
    };
    let mut rects = BTreeMap::new();
    rects.insert(GraphElementId::Node(behind), overlap);
    rects.insert(GraphElementId::Node(front), overlap);
    let wires: Vec<GraphWireProjection> = Vec::new();

    let hit = graph_hit_at(&rects, &wires, [120.0, 120.0]);
    assert_eq!(hit.kind, "node");
    assert_eq!(
        hit.id,
        front.to_string(),
        "overlap must resolve to the topmost (greatest-id) node, not the one below"
    );
}

#[test]
fn graph_elements_in_rect_selects_top_level_and_excludes_ports_and_edges() {
    let graph = rich_graph();
    let node_id = graph.nodes[0].id;
    let port_id = graph.nodes[0].ports[0].id;
    let group_id = graph.groups[0].id;
    let note_id = graph.notes[0].id;
    let edge_id = graph.edges[0].id;

    let mut rects = BTreeMap::new();
    rects.insert(
        GraphElementId::Node(node_id),
        Rect {
            x: 100.0,
            y: 100.0,
            width: 40.0,
            height: 20.0,
        },
    );
    // A port nested inside the node's rect.
    rects.insert(
        GraphElementId::Port(port_id),
        Rect {
            x: 110.0,
            y: 105.0,
            width: 12.0,
            height: 12.0,
        },
    );
    rects.insert(
        GraphElementId::Group(group_id),
        Rect {
            x: 300.0,
            y: 300.0,
            width: 80.0,
            height: 80.0,
        },
    );
    rects.insert(
        GraphElementId::Note(note_id),
        Rect {
            x: 500.0,
            y: 500.0,
            width: 30.0,
            height: 30.0,
        },
    );
    // A wire's loose bounding box that spans well beyond the node.
    rects.insert(
        GraphElementId::Edge(edge_id),
        Rect {
            x: 100.0,
            y: 100.0,
            width: 500.0,
            height: 500.0,
        },
    );

    // A band over the node selects the node but not the port nested inside it,
    // nor the edge whose bounding box also covers the band.
    let node_band = Rect {
        x: 90.0,
        y: 90.0,
        width: 60.0,
        height: 40.0,
    };
    assert_eq!(
        graph_elements_in_rect(&rects, node_band),
        vec![GraphElementId::Node(node_id)]
    );

    // A band spanning every rect selects only the node, group and note, in
    // stable id order (the BTreeMap key order).
    let all_band = Rect {
        x: 0.0,
        y: 0.0,
        width: 1000.0,
        height: 1000.0,
    };
    let mut expected = vec![
        GraphElementId::Node(node_id),
        GraphElementId::Group(group_id),
        GraphElementId::Note(note_id),
    ];
    expected.sort();
    assert_eq!(graph_elements_in_rect(&rects, all_band), expected);

    // A band far from every rect selects nothing.
    let empty_band = Rect {
        x: -1000.0,
        y: -1000.0,
        width: 10.0,
        height: 10.0,
    };
    assert!(graph_elements_in_rect(&rects, empty_band).is_empty());
}

#[test]
fn graph_elements_in_rect_counts_edge_touching_as_intersecting() {
    let node_id = rich_graph().nodes[0].id;
    let mut rects = BTreeMap::new();
    rects.insert(
        GraphElementId::Node(node_id),
        Rect {
            x: 100.0,
            y: 100.0,
            width: 40.0,
            height: 20.0,
        },
    );

    // A band whose right edge exactly meets the node's left edge counts as an
    // intersection (inclusive, matching rect_contains's boundary handling).
    let touching = Rect {
        x: 60.0,
        y: 100.0,
        width: 40.0,
        height: 20.0,
    };
    assert_eq!(
        graph_elements_in_rect(&rects, touching),
        vec![GraphElementId::Node(node_id)]
    );

    // A hair short of touching selects nothing.
    let apart = Rect {
        x: 60.0,
        y: 100.0,
        width: 39.99,
        height: 20.0,
    };
    assert!(graph_elements_in_rect(&rects, apart).is_empty());
}

#[test]
fn degenerate_zero_length_wire_measures_distance_to_its_origin() {
    let wire = GraphWireProjection {
        id: acacia_graph::EdgeId::new(),
        path: String::new(),
        start: [0.0, 0.0],
        control_a: [0.0, 0.0],
        control_b: [0.0, 0.0],
        end: [0.0, 0.0],
        selected: false,
        tint: [255; 3],
        live: None,
    };
    // Distance squared to [0, 0] from [2, 10] is 104 (> 49); replacing `+` with `-` in
    // `dx * dx + dy * dy` turns it into `4 - 100 = -96 <= 49` and falsely hits the wire.
    let miss = graph_hit_at(&BTreeMap::new(), std::slice::from_ref(&wire), [2.0, 10.0]);
    assert_eq!(miss.kind, "");
    let hit = graph_hit_at(&BTreeMap::new(), &[wire], [3.0, 4.0]);
    assert_eq!(hit.kind, "edge");
}
