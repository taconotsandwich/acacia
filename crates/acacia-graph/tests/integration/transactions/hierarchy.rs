use super::*;

fn with_children() -> (acacia_graph::GraphDocument, NodeId, [NodeId; 3]) {
    let mut graph = graph();
    let parent = graph.nodes[0].clone();
    let mut child = |offset: f32| {
        let mut node = parent.clone();
        node.id = NodeId::new();
        node.parent = Some(parent.id);
        node.ports.clear();
        node.position[1] += offset;
        graph.nodes.push(node.clone());
        node.id
    };
    let children = [child(10.0), child(20.0), child(30.0)];
    (graph, parent.id, children)
}

fn committed(
    graph: &acacia_graph::GraphDocument,
    command: GraphCommand,
) -> acacia_graph::GraphDocument {
    let mut transaction = GraphTransaction::begin(graph, 1, "edit", CoalesceKey::none()).unwrap();
    transaction.apply(command).unwrap();
    transaction.commit().unwrap().after().clone()
}

fn children_of(graph: &acacia_graph::GraphDocument, parent: NodeId) -> Vec<NodeId> {
    graph
        .children(Some(parent))
        .iter()
        .map(|node| node.id)
        .collect()
}

#[test]
fn a_node_moves_between_parents_and_cannot_move_inside_itself() {
    let (graph, parent, [first, second, _]) = with_children();
    let moved = committed(
        &graph,
        GraphCommand::SetNodeParent {
            node: second,
            parent: Some(first),
            order: Some(4),
        },
    );
    let node = moved.node(second).unwrap();
    assert_eq!((node.parent, node.order), (Some(first), Some(4)));
    assert_eq!(moved.subtree(parent).len(), 4);

    let mut transaction = GraphTransaction::begin(&moved, 1, "edit", CoalesceKey::none()).unwrap();
    let cycle = transaction.apply(GraphCommand::SetNodeParent {
        node: first,
        parent: Some(second),
        order: None,
    });
    assert!(cycle.is_err());
    assert_eq!(transaction.preview_document(), &moved);

    let top = committed(
        &moved,
        GraphCommand::SetNodeParent {
            node: second,
            parent: None,
            order: None,
        },
    );
    assert_eq!(top.node(second).unwrap().parent, None);
    assert_eq!(top.node(second).unwrap().order, None);
}

#[test]
fn children_take_the_order_they_are_given_and_refuse_a_stranger() {
    let (graph, parent, [first, second, third]) = with_children();
    let reordered = committed(
        &graph,
        GraphCommand::ReorderChildren {
            parent,
            children: vec![third, first, second],
        },
    );
    assert_eq!(children_of(&reordered, parent), [third, first, second]);

    let mut transaction =
        GraphTransaction::begin(&reordered, 1, "edit", CoalesceKey::none()).unwrap();
    let stranger = transaction.apply(GraphCommand::ReorderChildren {
        parent,
        children: vec![first, parent],
    });
    assert!(stranger.is_err());
    assert_eq!(transaction.preview_document(), &reordered);
}

#[test]
fn a_child_order_survives_the_source_it_is_spliced_into() {
    let (graph, parent, [first, second, third]) = with_children();
    let source = GraphSourceDocument::from_graph(graph).unwrap();
    let reordered = committed(
        source.graph(),
        GraphCommand::ReorderChildren {
            parent,
            children: vec![second, third, first],
        },
    );
    let updated = source.apply_document_change(&reordered).unwrap();
    let reread = GraphSourceDocument::parse(updated.source_bytes())
        .unwrap()
        .into_graph();
    assert_eq!(reread, reordered);
    assert_eq!(children_of(&reread, parent), [second, third, first]);
}

#[test]
fn a_node_with_no_order_writes_nothing_new_to_its_source() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    assert!(!source.source_text().contains("order = 0\nposition"));
    assert_eq!(source.graph().nodes[0].order, None);
    let rewritten = GraphSourceDocument::from_graph(source.graph().clone()).unwrap();
    assert!(
        rewritten
            .graph()
            .nodes
            .iter()
            .all(|node| node.order.is_none())
    );
}

#[test]
fn a_paste_lands_inside_the_parent_it_names_and_keeps_its_own_nesting() {
    let (graph, parent, [first, _, _]) = with_children();
    let mut fragment = GraphFragment::new(graph.domain.clone());
    let mut outer = graph.node(first).unwrap().clone();
    outer.parent = Some(NodeId::new());
    let mut inner = outer.clone();
    inner.id = NodeId::new();
    inner.parent = Some(outer.id);
    fragment.nodes = vec![outer.clone(), inner.clone()];

    let pasted = committed(
        &graph,
        GraphCommand::PasteFragment {
            fragment,
            offset: [0.0, 0.0],
            parent: Some(parent),
        },
    );
    let added = pasted
        .nodes
        .iter()
        .filter(|node| graph.node(node.id).is_none())
        .collect::<Vec<_>>();
    assert_eq!(added.len(), 2);
    let copy = added
        .iter()
        .find(|node| node.parent == Some(parent))
        .unwrap();
    let nested = added.iter().find(|node| node.id != copy.id).unwrap();
    assert_eq!(nested.parent, Some(copy.id));
}
