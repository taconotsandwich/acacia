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
