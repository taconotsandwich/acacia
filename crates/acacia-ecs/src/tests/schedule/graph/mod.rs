use super::*;
use acacia_core::ComponentTypeId;

mod pairwise;

fn comp_id(n: usize) -> ComponentTypeId {
    ComponentTypeId::from_raw_unchecked(n)
}

#[test]
fn no_conflict_no_edges() {
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_write(comp_id(2));
    let graph = SystemGraph::build(&[&a, &b], &[false, false]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 0);
    assert!(graph.dependencies(0).is_empty());
    assert!(graph.dependencies(1).is_empty());
    assert!(!graph.is_serial());
}

#[test]
fn extra_edge_creates_dependency_without_access_conflict() {
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_write(comp_id(2));
    let graph = SystemGraph::build_with_extra_edges(&[&a, &b], &[false, false], &[(0, 1)]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
    assert_eq!(graph.dependents(0), &[1]);
    assert!(graph.is_serial());
}

#[test]
fn duplicate_extra_edge_does_not_double_count_in_degree() {
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_read(comp_id(1));
    let graph = SystemGraph::build_with_extra_edges(&[&a, &b], &[false, false], &[(0, 1), (0, 1)]);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
}

#[test]
#[should_panic(expected = "system dependency edges must reference registered systems")]
fn out_of_range_extra_edge_fails_closed() {
    let access = Access::new();
    let _ = SystemGraph::build_with_extra_edges(&[&access], &[false], &[(0, 1)]);
}

#[test]
#[should_panic(expected = "system dependency graph must be acyclic before execution")]
fn self_extra_edge_fails_closed() {
    let access = Access::new();
    let _ = SystemGraph::build_with_extra_edges(&[&access], &[false], &[(0, 0)]);
}

#[test]
#[should_panic(expected = "system dependency graph must be acyclic before execution")]
fn cyclic_extra_edges_fail_closed() {
    let first = Access::new();
    let second = Access::new();
    let _ = SystemGraph::build_with_extra_edges(&[&first, &second], &[false, false], &[(0, 1), (1, 0)]);
}

#[test]
fn write_write_conflict_creates_edge() {
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_write(comp_id(1));
    let graph = SystemGraph::build(&[&a, &b], &[false, false]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
}

#[test]
fn write_read_conflict_creates_edge() {
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_read(comp_id(1));
    let graph = SystemGraph::build(&[&a, &b], &[false, false]);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
}

#[test]
fn read_read_no_edge() {
    let mut a = Access::new();
    a.add_component_read(comp_id(1));
    let mut b = Access::new();
    b.add_component_read(comp_id(1));
    let graph = SystemGraph::build(&[&a, &b], &[false, false]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 0);
}

#[test]
fn exclusive_system_creates_barrier() {
    // Three systems: [normal, exclusive, normal]
    // Exclusive should depend on system 0, and system 2 should depend on exclusive.
    let a = Access::new();
    let b = Access::new();
    let c = Access::new();
    let graph = SystemGraph::build(&[&a, &b, &c], &[false, true, false]);
    // System 1 (exclusive) depends on system 0
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
    // System 2 depends on system 1 (exclusive)
    assert_eq!(graph.in_degree(2), 1);
    assert_eq!(graph.dependencies(2), &[1]);
}

#[test]
fn deterministic_output() {
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_write(comp_id(1));
    let mut c = Access::new();
    c.add_component_write(comp_id(1));

    let g1 = SystemGraph::build(&[&a, &b, &c], &[false, false, false]);
    let g2 = SystemGraph::build(&[&a, &b, &c], &[false, false, false]);

    for i in 0..3 {
        assert_eq!(g1.dependencies(i), g2.dependencies(i));
        assert_eq!(g1.in_degree(i), g2.in_degree(i));
    }
}

#[test]
fn chain_of_conflicts() {
    // A writes comp 1, B reads comp 1 + writes comp 2, C reads comp 2
    // A->B (write/read comp 1), B->C (write/read comp 2), A has no edge to C
    let mut a = Access::new();
    a.add_component_write(comp_id(1));
    let mut b = Access::new();
    b.add_component_read(comp_id(1));
    b.add_component_write(comp_id(2));
    let mut c = Access::new();
    c.add_component_read(comp_id(2));
    let graph = SystemGraph::build(&[&a, &b, &c], &[false, false, false]);
    assert_eq!(graph.in_degree(0), 0);
    assert_eq!(graph.in_degree(1), 1);
    assert_eq!(graph.dependencies(1), &[0]);
    assert_eq!(graph.in_degree(2), 1);
    assert_eq!(graph.dependencies(2), &[1]);
}

#[test]
fn empty_graph() {
    let graph = SystemGraph::build(&[], &[]);
    assert_eq!(graph.len(), 0);
    assert!(graph.is_serial());
}

#[test]
fn single_system() {
    let a = Access::new();
    let graph = SystemGraph::build(&[&a], &[false]);
    assert_eq!(graph.len(), 1);
    assert_eq!(graph.in_degree(0), 0);
    assert!(graph.is_serial());
}
