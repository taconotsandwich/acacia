/// Entities whose indices lie in and across the runs the tree keeps nodes in.
fn spread_entities() -> Vec<Entity> {
    [0, 1, 15, 16, 17, 31, 32, 255, 256, 70_000]
        .into_iter()
        .map(|index| Entity::new(index, 1 + index % 3))
        .collect()
}

#[test]
fn nodes_are_found_by_entity_at_any_index() {
    let mut tree = LayoutTree::new();
    let entities = spread_entities();
    let nodes: Vec<_> = entities
        .iter()
        .map(|&entity| tree.add_node(taffy::Style::default(), entity))
        .collect();
    for (&node, &entity) in nodes.iter().zip(&entities) {
        assert!(tree.contains(node));
        assert_eq!(tree.node_data(node).entity, entity);
        tree.node_data_mut(node).size_revision = u64::from(entity.index());
    }
    for (&node, &entity) in nodes.iter().zip(&entities) {
        assert_eq!(tree.node_data(node).size_revision, u64::from(entity.index()));
    }
}

#[test]
fn removing_a_node_leaves_the_others_of_its_run() {
    let mut tree = LayoutTree::new();
    let entities = spread_entities();
    let nodes: Vec<_> = entities
        .iter()
        .map(|&entity| tree.add_node(taffy::Style::default(), entity))
        .collect();
    for (removed, &node) in nodes.iter().enumerate() {
        tree.remove_node(node);
        assert!(!tree.contains(node));
        for (index, &other) in nodes.iter().enumerate() {
            assert_eq!(tree.contains(other), index > removed, "node {index} after removing {removed}");
        }
    }
    for (&node, &entity) in nodes.iter().zip(&entities) {
        assert_eq!(tree.add_node(taffy::Style::default(), entity), node);
        assert_eq!(tree.node_data(node).entity, entity);
    }
}

#[test]
fn a_node_is_not_found_by_another_generation_of_its_index() {
    let mut tree = LayoutTree::new();
    let node = tree.add_node(taffy::Style::default(), Entity::new(300, 2));
    assert!(tree.contains(node));
    assert!(!tree.contains(entity_to_node_id(Entity::new(300, 1))));
    assert!(!tree.contains(entity_to_node_id(Entity::new(300, 3))));
    assert!(!tree.contains(entity_to_node_id(Entity::new(300, 0))));
    assert!(!tree.contains(entity_to_node_id(Entity::new(301, 2))));
    assert!(!tree.contains(entity_to_node_id(Entity::new(900, 2))));
}

#[test]
#[should_panic(expected = "stale layout node id")]
fn another_generation_of_a_live_index_panics_on_access() {
    let mut tree = LayoutTree::new();
    tree.add_node(taffy::Style::default(), Entity::new(300, 2));
    let _ = tree.node_data(entity_to_node_id(Entity::new(300, 1)));
}

#[test]
#[should_panic(expected = "duplicate layout node for entity")]
fn adding_an_entity_twice_panics() {
    let mut tree = LayoutTree::new();
    tree.add_node(taffy::Style::default(), Entity::new(300, 2));
    tree.add_node(taffy::Style::default(), Entity::new(300, 2));
}

#[test]
fn generations_of_one_index_live_side_by_side() {
    let mut tree = LayoutTree::new();
    let generations = [Entity::new(9, 1), Entity::new(9, 2), Entity::new(9, 3)];
    let nodes: Vec<_> = generations
        .iter()
        .map(|&entity| tree.add_node(taffy::Style::default(), entity))
        .collect();
    for (&node, &entity) in nodes.iter().zip(&generations) {
        assert!(tree.contains(node));
        assert_eq!(tree.node_data(node).entity, entity);
        tree.node_data_mut(node).size_revision = u64::from(entity.generation());
    }
    for (&node, &entity) in nodes.iter().zip(&generations) {
        assert_eq!(tree.node_data(node).size_revision, u64::from(entity.generation()));
    }

    tree.remove_node(nodes[1]);
    assert!(tree.contains(nodes[0]));
    assert!(!tree.contains(nodes[1]));
    assert!(tree.contains(nodes[2]));

    tree.remove_node(nodes[2]);
    assert!(tree.contains(nodes[0]));
    assert!(!tree.contains(nodes[2]));
    assert_eq!(tree.node_data(nodes[0]).entity, generations[0]);

    assert_eq!(tree.add_node(taffy::Style::default(), generations[2]), nodes[2]);
    assert_eq!(tree.node_data(nodes[2]).entity, generations[2]);
    assert_eq!(tree.node_data(nodes[0]).size_revision, 1);
    tree.remove_node(nodes[0]);
    assert!(!tree.contains(nodes[0]));
    assert!(tree.contains(nodes[2]));
}

#[test]
fn anonymous_nodes_keep_apart_from_entities_of_their_index() {
    let mut tree = LayoutTree::new();
    let owner = Entity::new(40, 1);
    let anonymous: Vec<_> = (0..600)
        .map(|_| tree.add_anonymous_node(taffy::Style::default(), owner))
        .collect();
    let entities: Vec<_> = anonymous
        .iter()
        .map(|&node| Entity::new(node_id_to_entity(node).index(), 1))
        .collect();
    let nodes: Vec<_> = entities
        .iter()
        .map(|&entity| tree.add_node(taffy::Style::default(), entity))
        .collect();
    for ((&anonymous, &node), &entity) in anonymous.iter().zip(&nodes).zip(&entities) {
        assert_ne!(anonymous, node);
        assert_eq!(tree.node_data(anonymous).entity, owner);
        assert_eq!(tree.node_data(node).entity, entity);
    }
    for &node in &nodes {
        tree.remove_node(node);
    }
    for (&anonymous, &node) in anonymous.iter().zip(&nodes) {
        assert!(tree.contains(anonymous));
        assert!(!tree.contains(node));
    }
    for &node in &anonymous[..599] {
        tree.remove_node(node);
    }
    assert!(!tree.contains(anonymous[0]));
    assert!(!tree.contains(anonymous[598]));
    assert!(tree.contains(anonymous[599]));
    let next = tree.add_anonymous_node(taffy::Style::default(), owner);
    assert!(!anonymous.contains(&next));
    assert!(tree.contains(next));
}
