use alloc::vec::Vec;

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
    serial: bool,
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
        let serial = graph
            .has_unique_topological_order()
            .expect("validated system dependency graph must remain acyclic");
        Self { graph, serial }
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

    /// Returns true when dependency ordering admits no parallel frontier.
    pub fn is_serial(&self) -> bool {
        self.serial
    }

    /// Returns a clone of the full in-degree vector, useful for initializing
    /// atomic counters in the executor.
    pub fn initial_in_degrees(&self) -> Vec<usize> {
        self.graph.initial_in_degrees()
    }
}

#[cfg(test)]
#[path = "../tests/schedule/graph/mod.rs"]
mod tests;
