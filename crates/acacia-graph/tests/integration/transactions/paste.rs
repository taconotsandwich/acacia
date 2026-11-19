use super::*;

#[test]
fn paste_allocates_and_rewrites_every_internal_identity() {
    let graph = graph();
    let old_nodes = graph
        .nodes
        .iter()
        .map(|node| node.id)
        .collect::<HashSet<_>>();
    let old_ports = graph
        .nodes
        .iter()
        .flat_map(|node| node.ports.iter().map(|port| port.id))
        .collect::<HashSet<_>>();
    let old_variable = graph.variables[0].id;
    let mut fragment = GraphFragment::new(graph.domain.clone());
    fragment.nodes = graph.nodes.clone();
    fragment.edges = graph.edges.clone();
    fragment.variables = graph.variables.clone();
    fragment.groups = graph.groups.clone();
    fragment.notes = graph.notes.clone();
    fragment.nodes[0].properties.insert(
        "acacia.test.variable_ref".parse().unwrap(),
        GraphValue::Variable(old_variable),
    );
    fragment.nodes[1].ports[0].default_value = Some(GraphValue::Node(graph.nodes[0].id));

    let mut transaction = GraphTransaction::begin(&graph, 5, "paste", CoalesceKey::none()).unwrap();
    let first = transaction
        .apply(GraphCommand::PasteFragment {
            fragment: fragment.clone(),
            offset: [100.0, 50.0],
            parent: None,
        })
        .unwrap();
    let second = transaction
        .apply(GraphCommand::PasteFragment {
            fragment,
            offset: [200.0, 100.0],
            parent: None,
        })
        .unwrap();
    let first_ids = first.created.iter().copied().collect::<HashSet<_>>();
    let second_ids = second.created.iter().copied().collect::<HashSet<_>>();
    assert!(first_ids.is_disjoint(&second_ids));
    let commit = transaction.commit().unwrap();

    let new_nodes = commit
        .after()
        .nodes
        .iter()
        .filter(|node| !old_nodes.contains(&node.id))
        .collect::<Vec<_>>();
    assert_eq!(new_nodes.len(), graph.nodes.len() * 2);
    assert!(new_nodes.iter().all(|node| !old_nodes.contains(&node.id)));
    assert!(
        new_nodes
            .iter()
            .flat_map(|node| &node.ports)
            .all(|port| !old_ports.contains(&port.id))
    );

    let first_source = new_nodes
        .iter()
        .find(|node| node.position == [110.0, 70.0])
        .unwrap();
    let first_variable = commit
        .after()
        .variables
        .iter()
        .find(|variable| {
            variable.id != old_variable
                && first_ids.contains(&GraphElementId::Variable(variable.id))
        })
        .unwrap();
    assert_eq!(
        first_source
            .properties
            .get(&"acacia.test.variable_ref".parse().unwrap()),
        Some(&GraphValue::Variable(first_variable.id))
    );
    let first_output = new_nodes
        .iter()
        .find(|node| node.position == [400.0, 70.0])
        .unwrap();
    assert_eq!(
        first_output.ports[0].default_value,
        Some(GraphValue::Node(first_source.id))
    );
    let first_edge = commit
        .after()
        .edges
        .iter()
        .find(|edge| first_ids.contains(&GraphElementId::Edge(edge.id)))
        .unwrap();
    assert!(first_ids.contains(&GraphElementId::Node(first_edge.from.node)));
    assert!(first_ids.contains(&GraphElementId::Node(first_edge.to.node)));
    assert!(first_ids.contains(&GraphElementId::Port(first_edge.from.port.unwrap())));
    assert!(first_ids.contains(&GraphElementId::Port(first_edge.to.port.unwrap())));
    assert!(
        commit
            .changes()
            .added
            .iter()
            .all(|element| first_ids.contains(element) || second_ids.contains(element))
    );
}

#[test]
fn from_selection_round_trips_through_paste_with_fresh_ids() {
    let mut graph = graph();
    let node_a = graph.nodes[0].id;
    let node_b = graph.nodes[1].id;
    let variable = graph.variables[0].id;
    let group = graph.groups[0].id;
    let note = graph.notes[0].id;
    // Give the source node a reference to the variable so the paste's ref
    // rewrite is observable on a fragment built from a live selection.
    graph.nodes[0].properties.insert(
        "acacia.test.variable_ref".parse().unwrap(),
        GraphValue::Variable(variable),
    );

    let fragment = GraphFragment::from_selection(
        &graph,
        [
            GraphElementId::Node(node_a),
            GraphElementId::Node(node_b),
            GraphElementId::Variable(variable),
            GraphElementId::Group(group),
            GraphElementId::Note(note),
        ],
    );
    // Both endpoints are selected, so the connecting wire rides along.
    assert_eq!(fragment.nodes.len(), 2);
    assert_eq!(fragment.edges.len(), 1);

    let old_nodes = graph
        .nodes
        .iter()
        .map(|node| node.id)
        .collect::<HashSet<_>>();

    let mut transaction =
        GraphTransaction::begin(&graph, 9, "paste selection", CoalesceKey::none()).unwrap();
    let first = transaction
        .apply(GraphCommand::PasteFragment {
            fragment: fragment.clone(),
            offset: [40.0, 40.0],
            parent: None,
        })
        .unwrap();
    let second = transaction
        .apply(GraphCommand::PasteFragment {
            fragment,
            offset: [80.0, 80.0],
            parent: None,
        })
        .unwrap();
    // Re-pasting the SAME fragment allocates a disjoint identity set.
    let first_ids = first.created.iter().copied().collect::<HashSet<_>>();
    let second_ids = second.created.iter().copied().collect::<HashSet<_>>();
    assert!(first_ids.is_disjoint(&second_ids));
    let commit = transaction.commit().unwrap();

    // The first paste offsets node A from [10,20] to [50,60] with a fresh id.
    let pasted_a = commit
        .after()
        .nodes
        .iter()
        .find(|node| node.position == [50.0, 60.0])
        .unwrap();
    assert!(!old_nodes.contains(&pasted_a.id));
    // Its variable reference now points at the freshly-pasted variable, not the
    // original -- the ref was rewritten through the same remap table.
    let pasted_variable = commit
        .after()
        .variables
        .iter()
        .find(|candidate| {
            candidate.id != variable && first_ids.contains(&GraphElementId::Variable(candidate.id))
        })
        .unwrap();
    assert_eq!(
        pasted_a
            .properties
            .get(&"acacia.test.variable_ref".parse().unwrap()),
        Some(&GraphValue::Variable(pasted_variable.id))
    );
    // The group's top-left corner shifted by the same offset: (0,0) -> (40,40).
    let pasted_group = commit
        .after()
        .groups
        .iter()
        .find(|candidate| first_ids.contains(&GraphElementId::Group(candidate.id)))
        .unwrap();
    assert_eq!(pasted_group.bounds[0], 40.0);
    assert_eq!(pasted_group.bounds[1], 40.0);
    // The note moved from [20,260] to [60,300].
    let pasted_note = commit
        .after()
        .notes
        .iter()
        .find(|candidate| first_ids.contains(&GraphElementId::Note(candidate.id)))
        .unwrap();
    assert_eq!(pasted_note.position, [60.0, 300.0]);
    // The wire between the two selected nodes was preserved and re-homed onto
    // the pasted node ids.
    let pasted_edge = commit
        .after()
        .edges
        .iter()
        .find(|edge| first_ids.contains(&GraphElementId::Edge(edge.id)))
        .unwrap();
    assert!(first_ids.contains(&GraphElementId::Node(pasted_edge.from.node)));
    assert!(first_ids.contains(&GraphElementId::Node(pasted_edge.to.node)));
}

#[test]
fn incompatible_paste_does_not_change_preview() {
    let graph = graph();
    let fragment = GraphFragment::new(descriptor("another.domain").unwrap());
    let mut transaction =
        GraphTransaction::begin(&graph, 0, "bad paste", CoalesceKey::none()).unwrap();
    assert!(matches!(
        transaction.apply(GraphCommand::PasteFragment {
            fragment,
            offset: [0.0, 0.0],
            parent: None,
        }),
        Err(GraphTransactionError::Command { .. })
    ));
    assert_eq!(transaction.preview_document(), &graph);
    assert!(transaction.commands().is_empty());
}
