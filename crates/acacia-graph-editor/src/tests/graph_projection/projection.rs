use super::*;

#[test]
fn projection_is_stable_when_source_node_and_edge_order_changes() {
    let graph = rich_graph();
    let first = GraphProjector::default().project(&graph, &HashSet::new());
    let mut reordered = graph;
    reordered.nodes.reverse();
    reordered.edges.reverse();
    let second = GraphProjector::default().project(&reordered, &HashSet::new());
    // Every row vector is id-sorted before projection, so permuting the source
    // order leaves the projected geometry identical element for element.
    assert_eq!(first.nodes, second.nodes);
    assert_eq!(first.ports, second.ports);
    assert_eq!(first.wires, second.wires);
    assert_eq!(first.groups, second.groups);
    assert_eq!(first.notes, second.notes);
    assert_eq!(first.properties, second.properties);
    assert_eq!(first.element_rects, second.element_rects);
}

#[test]
fn fixed_origin_preview_moves_connected_geometry_without_shifting_other_nodes() {
    let mut graph = rich_graph();
    let projector = GraphProjector::default();
    let before = projector.project(&graph, &HashSet::new());
    graph.nodes[0].position[0] -= 1000.0;
    graph.nodes[0].position[1] += 80.0;
    let preview = projector.project_at_origin(&graph, &HashSet::new(), before.origin);
    assert_eq!(preview.origin, before.origin);
    assert_eq!(preview.nodes[1], before.nodes[1]);
    assert_eq!(preview.nodes[0].rect.x, before.nodes[0].rect.x - 1000.0);
    assert_eq!(
        preview.ports[0].anchor,
        [before.ports[0].anchor[0] - 1000.0, before.ports[0].anchor[1] + 80.0]
    );
    assert_eq!(
        preview.wires[0].start,
        [before.wires[0].start[0] - 1000.0, before.wires[0].start[1] + 80.0]
    );
    assert_eq!(preview.wires[0].end, before.wires[0].end);
    assert_ne!(preview.wires[0].path, before.wires[0].path);
}

#[test]
fn projection_fixture_is_the_strict_graph_envelope() {
    let source = String::from_utf8(RICH.to_vec()).unwrap();
    assert!(source.contains(&format!("schema = \"{GRAPH_SCHEMA}\"")));
}

#[test]
fn edge_geometry_is_addressable_by_stable_edge_id() {
    let graph = rich_graph();
    let edge: EdgeId = graph.edges[0].id;
    let projection = GraphProjector::default().project(&graph, &HashSet::new());
    assert!(projection.element_rects.contains_key(&GraphElementId::Edge(edge)));
}

#[test]
fn manipulator_rows_share_ids_and_geometry_with_the_projection() {
    let graph = rich_graph();
    let selected = HashSet::from([
        GraphElementId::Node(graph.nodes[0].id),
        GraphElementId::Port(graph.nodes[0].ports[0].id),
        GraphElementId::Edge(graph.edges[0].id),
        GraphElementId::Group(graph.groups[0].id),
        GraphElementId::Note(graph.notes[0].id),
    ]);
    let projection = GraphProjector::default().project(&graph, &selected);

    assert_eq!(projection.nodes.len(), graph.nodes.len());
    assert_eq!(projection.ports.len(), 3);
    assert_eq!(projection.wires.len(), graph.edges.len());
    assert_eq!(projection.groups.len(), graph.groups.len());
    assert_eq!(projection.notes.len(), graph.notes.len());
    assert!(projection.nodes.iter().any(|row| row.selected));
    assert!(projection.ports.iter().any(|row| row.selected));
    assert!(projection.wires.iter().any(|row| row.selected));
    assert!(projection.groups.iter().any(|row| row.selected));
    assert!(projection.notes.iter().any(|row| row.selected));

    for node in &projection.nodes {
        assert_eq!(projection.element_rects[&GraphElementId::Node(node.id)], node.rect);
    }
    for port in &projection.ports {
        assert_eq!(projection.element_rects[&GraphElementId::Port(port.id)], port.rect);
        assert_eq!(projection.port_anchors[&port.id], port.anchor);
    }
}

#[test]
fn cubic_wire_hit_test_selects_nearby_wire_only() {
    let graph = rich_graph();
    let projection = GraphProjector::default().project(&graph, &HashSet::new());
    let wire = &projection.wires[0];
    let tangent = ((wire.end[0] - wire.start[0]).abs() * 0.5).clamp(48.0, 180.0);
    let midpoint = cubic_point(
        wire.start,
        [wire.start[0] + tangent, wire.start[1]],
        [wire.end[0] - tangent, wire.end[1]],
        wire.end,
        0.5,
    );
    assert_eq!(graph_wire_at(&projection.wires, midpoint, 6.0), Some(wire.id));
    assert_eq!(
        graph_wire_at(&projection.wires, [midpoint[0], midpoint[1] + 40.0], 6.0),
        None
    );
}

#[test]
fn port_tint_is_deterministic_and_muted() {
    let graph = rich_graph();
    let key = graph.nodes[0].ports[0].data_type.key.clone();
    // Stable across calls (hand-rolled FNV-1a, not a randomized hasher)...
    assert_eq!(port_tint(&key), port_tint(&key));
    // ...and every resolved tint is one of the eight curated hues.
    for node in &graph.nodes {
        for port in &node.ports {
            assert!(TINT_PALETTE.contains(&port_tint(&port.data_type.key)));
        }
    }
    let other = DescriptorKey::new("acacia.graph.vector3").unwrap();
    assert!(TINT_PALETTE.contains(&port_tint(&other)));
}

#[test]
fn wire_inherits_source_port_tint() {
    let mut graph = rich_graph();
    let edge_id = graph.edges[0].id;
    let to_port = graph.edges[0].to.port.unwrap();
    let from_port = graph.edges[0].from.port.unwrap();
    let source_tint = port_tint(&graph.port(from_port).unwrap().1.data_type.key);

    // Retint the destination to a type that hashes to a different palette
    // entry, so the assertion pins the SOURCE tint rather than the
    // equal-by-default float tint shared by both endpoints in the fixture.
    let contrast = (0u32..)
        .map(|n| DescriptorKey::new(format!("acacia.graph.contrast.{n}")).unwrap())
        .find(|key| port_tint(key) != source_tint)
        .unwrap();
    for node in &mut graph.nodes {
        for port in &mut node.ports {
            if port.id == to_port {
                port.data_type = acacia_graph::descriptor(contrast.as_str()).unwrap();
            }
        }
    }

    let projection = GraphProjector::default().project(&graph, &HashSet::new());
    let wire = projection.wires.iter().find(|wire| wire.id == edge_id).unwrap();
    assert_eq!(wire.tint, source_tint);
    assert_ne!(wire.tint, port_tint(&contrast));
}

#[test]
fn connected_ports_marked_and_stable() {
    let graph = rich_graph();
    let first = GraphProjector::default().project(&graph, &HashSet::new());

    // The fixture wires one output into one input and leaves a second output
    // unconnected, so both branches of the flag are exercised.
    assert!(first.ports.iter().any(|port| port.connected));
    assert!(first.ports.iter().any(|port| !port.connected));

    // Permuting source node/edge order must not change any connected flag.
    let mut reordered = graph;
    reordered.nodes.reverse();
    reordered.edges.reverse();
    let second = GraphProjector::default().project(&reordered, &HashSet::new());

    let flags = |projection: &GraphProjection| {
        let mut rows = projection
            .ports
            .iter()
            .map(|port| (port.id, port.connected))
            .collect::<Vec<_>>();
        rows.sort_by_key(|(id, _)| *id);
        rows
    };
    assert_eq!(flags(&first), flags(&second));
    assert_eq!(first.ports, second.ports);
}

#[test]
fn apply_node_previews_attaches_and_clears_failed_messages() {
    let graph = rich_graph();
    let mut projection = GraphProjector::default().project(&graph, &HashSet::new());
    let first_id = projection.nodes[0].id;
    let second_id = projection.nodes[1].id;

    projection.apply_node_previews(&[
        GraphNodePreviewAnswer {
            node: first_id,
            payload: GraphNodePreviewPayload::Failed {
                message: "boom".to_string(),
            },
        },
        GraphNodePreviewAnswer {
            node: second_id,
            payload: GraphNodePreviewPayload::Summary {
                text: "OK".to_string(),
                detail: "ready".to_string(),
            },
        },
    ]);
    assert_eq!(projection.nodes[0].preview_error.as_deref(), Some("boom"));
    assert_eq!(projection.nodes[1].preview_error, None);

    projection.apply_node_previews(&[GraphNodePreviewAnswer {
        node: first_id,
        payload: GraphNodePreviewPayload::Pending,
    }]);
    assert_eq!(projection.nodes[0].preview_error, None);
}
