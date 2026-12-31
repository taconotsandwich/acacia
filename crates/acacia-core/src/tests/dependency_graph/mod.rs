use super::*;

#[test]
fn graph_orders_dependencies_deterministically() {
    let graph = DependencyGraph::new(5, [(0, 3), (2, 3), (1, 4), (0, 3)]).unwrap();

    assert_eq!(graph.dependencies(3), &[0, 2]);
    assert_eq!(graph.dependents(0), &[3]);
    assert_eq!(graph.in_degree(3), 2);
    assert_eq!(graph.topological_order().unwrap(), vec![0, 1, 2, 3, 4]);
}

#[test]
fn unique_order_distinguishes_serial_and_parallel_frontiers() {
    let serial = DependencyGraph::new(4, [(0, 1), (1, 2), (2, 3)]).unwrap();
    let parallel = DependencyGraph::new(4, [(0, 2), (1, 2), (2, 3)]).unwrap();

    assert!(serial.has_unique_topological_order().unwrap());
    assert!(!parallel.has_unique_topological_order().unwrap());
}

#[test]
fn graph_reports_out_of_bounds_edges() {
    assert_eq!(
        DependencyGraph::new(2, [(2, 0)]),
        Err(DependencyGraphError::NodeOutOfBounds {
            from: 2,
            to: 0,
            node_count: 2,
        })
    );
}

#[test]
fn graph_reports_unresolved_cycle_nodes() {
    let graph = DependencyGraph::new(4, [(0, 1), (1, 2), (2, 1), (2, 3)]).unwrap();

    assert_eq!(
        graph.topological_order(),
        Err(DependencyGraphError::Cycle {
            unresolved_nodes: vec![1, 2, 3],
        })
    );
    assert_eq!(
        graph.has_unique_topological_order(),
        Err(DependencyGraphError::Cycle {
            unresolved_nodes: vec![1, 2, 3],
        })
    );
}

#[test]
fn a_graph_with_nodes_is_not_empty() {
    let graph = DependencyGraph::new(1, []).unwrap();

    assert!(!graph.is_empty());
    assert_eq!(graph.len(), 1);
    assert_eq!(graph.topological_order().unwrap(), vec![0]);
}

#[test]
fn empty_graph_has_an_empty_order() {
    let graph = DependencyGraph::new(0, []).unwrap();

    assert!(graph.is_empty());
    assert_eq!(graph.topological_order().unwrap(), Vec::<usize>::new());
    assert!(graph.has_unique_topological_order().unwrap());
}

#[test]
fn edges_in_any_order_with_repeats_give_sorted_lists_without_repeats() {
    let graph = DependencyGraph::new(4, [(3, 0), (1, 0), (3, 0), (2, 0), (1, 0), (3, 2), (1, 2), (0, 0)]).unwrap();

    assert_eq!(graph.dependencies(0), &[0, 1, 2, 3]);
    assert_eq!(graph.dependencies(2), &[1, 3]);
    assert_eq!(graph.dependents(1), &[0, 2]);
    assert_eq!(graph.dependents(3), &[0, 2]);
    assert_eq!(graph.dependents(0), &[0]);
    assert_eq!(graph.initial_in_degrees(), vec![4, 0, 2, 0]);
}

#[test]
fn first_out_of_bounds_edge_is_the_one_reported() {
    assert_eq!(
        DependencyGraph::new(2, [(0, 1), (0, 5), (7, 0)]),
        Err(DependencyGraphError::NodeOutOfBounds {
            from: 0,
            to: 5,
            node_count: 2,
        })
    );
}

#[test]
fn lists_match_sets_built_edge_by_edge() {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |bound: usize| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % bound
    };
    for _ in 0..64 {
        let node_count = 1 + below(24);
        let edges: Vec<(usize, usize)> = (0..below(200))
            .map(|_| (below(node_count), below(node_count)))
            .collect();
        let mut dependencies = vec![BTreeSet::new(); node_count];
        let mut dependents = vec![BTreeSet::new(); node_count];
        for &(from, to) in &edges {
            dependencies[to].insert(from);
            dependents[from].insert(to);
        }

        let graph = DependencyGraph::new(node_count, edges).unwrap();

        for node in 0..node_count {
            let expected: Vec<usize> = dependencies[node].iter().copied().collect();
            assert_eq!(graph.dependencies(node), expected);
            let expected: Vec<usize> = dependents[node].iter().copied().collect();
            assert_eq!(graph.dependents(node), expected);
            assert_eq!(graph.in_degree(node), dependencies[node].len());
        }
    }
}
