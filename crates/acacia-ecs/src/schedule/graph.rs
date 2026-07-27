use crate::query::access::Access;
use acacia_core::DependencyGraph;

/// Dependency graph for parallel system execution within a phase.
///
/// Built from each system's `Access` declaration. If system i and system j
/// conflict (i < j in insertion order), an edge i -> j is added, meaning
/// j must wait for i to complete.
///
/// Exclusive systems act as full barriers: they depend on all prior systems
/// and all subsequent systems depend on them.
pub struct SystemGraph {
    graph: DependencyGraph,
}

impl SystemGraph {
    /// Build a dependency graph from the access patterns and exclusivity flags
    /// of each system.
    ///
    /// For each pair `(i, j)` where `i < j`:
    /// - If either system is exclusive, or their accesses conflict, an edge
    ///   `i -> j` is added (j depends on i).
    pub fn build(accesses: &[&Access], exclusive: &[bool]) -> Self {
        Self::build_with_extra_edges(accesses, exclusive, &[])
    }

    /// Build a dependency graph and include explicit ordering edges.
    ///
    /// `extra_edges` contains `(from, to)` system indices. Each edge means
    /// `to` must wait for `from`, even when the two systems do not conflict by
    /// ECS access.
    pub fn build_with_extra_edges(
        accesses: &[&Access],
        exclusive: &[bool],
        extra_edges: &[(usize, usize)],
    ) -> Self {
        assert_eq!(
            accesses.len(),
            exclusive.len(),
            "system access and exclusivity declarations must have equal lengths"
        );
        let n = accesses.len();
        let mut edges = Vec::new();

        for i in 0..n {
            for j in (i + 1)..n {
                if exclusive[i] || exclusive[j] || accesses[i].conflicts_with(accesses[j]) {
                    edges.push((i, j));
                }
            }
        }
        edges.extend_from_slice(extra_edges);

        let graph = DependencyGraph::new(n, edges)
            .expect("system dependency edges must reference registered systems");
        graph
            .topological_order()
            .expect("system dependency graph must be acyclic before execution");
        Self { graph }
    }

    /// Returns the list of system indices that must complete before `index` runs.
    pub fn dependencies(&self, index: usize) -> &[usize] {
        self.graph.dependencies(index)
    }

    /// Returns the list of system indices that depend on `index` completing.
    pub fn dependents(&self, index: usize) -> &[usize] {
        self.graph.dependents(index)
    }

    /// Returns the in-degree (number of predecessors) of the system at `index`.
    pub fn in_degree(&self, index: usize) -> usize {
        self.graph.in_degree(index)
    }

    /// Returns the number of systems in the graph.
    pub fn len(&self) -> usize {
        self.graph.len()
    }

    /// Returns true if the graph contains no systems.
    pub fn is_empty(&self) -> bool {
        self.graph.is_empty()
    }

    /// Returns a clone of the full in-degree vector, useful for initializing
    /// atomic counters in the executor.
    pub fn initial_in_degrees(&self) -> Vec<usize> {
        self.graph.initial_in_degrees()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::ComponentTypeId;

    fn comp_id(n: usize) -> ComponentTypeId {
        ComponentTypeId(n)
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
    }

    #[test]
    fn duplicate_extra_edge_does_not_double_count_in_degree() {
        let mut a = Access::new();
        a.add_component_write(comp_id(1));
        let mut b = Access::new();
        b.add_component_read(comp_id(1));
        let graph =
            SystemGraph::build_with_extra_edges(&[&a, &b], &[false, false], &[(0, 1), (0, 1)]);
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
        let _ = SystemGraph::build_with_extra_edges(
            &[&first, &second],
            &[false, false],
            &[(0, 1), (1, 0)],
        );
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
    }

    #[test]
    fn single_system() {
        let a = Access::new();
        let graph = SystemGraph::build(&[&a], &[false]);
        assert_eq!(graph.len(), 1);
        assert_eq!(graph.in_degree(0), 0);
    }
}
