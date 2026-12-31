use alloc::vec;
use alloc::vec::Vec;
use core::any::TypeId;

use crate::query::access::{Access, LogicalAccessKey};
use acacia_core::__private::collections::HashMap;
use acacia_core::{ComponentTypeId, DependencyGraph};

/// One thing a system declares that it reads or writes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum AccessKey {
    Component(ComponentTypeId),
    Resource(TypeId),
    Event(TypeId),
    Logical(LogicalAccessKey),
    EntityAllocator,
    WorldStructuralAllocation,
}

/// The systems seen so far that read or write one key, in insertion order.
#[derive(Default)]
struct KeyUsers {
    readers: Vec<usize>,
    writers: Vec<usize>,
}

/// Call `visit` with every key of `access` and whether the access writes it.
fn for_each_key(access: &Access, mut visit: impl FnMut(AccessKey, bool)) {
    for &id in access.component_reads() {
        visit(AccessKey::Component(id), false);
    }
    for &id in access.component_writes() {
        visit(AccessKey::Component(id), true);
    }
    for &id in access.resource_reads() {
        visit(AccessKey::Resource(id), false);
    }
    for &id in access.resource_writes() {
        visit(AccessKey::Resource(id), true);
    }
    for &id in access.event_reads() {
        visit(AccessKey::Event(id), false);
    }
    for &id in access.event_writes() {
        visit(AccessKey::Event(id), true);
    }
    for &key in access.logical_reads() {
        visit(AccessKey::Logical(key), false);
    }
    for &key in access.logical_writes() {
        visit(AccessKey::Logical(key), true);
    }
    if access.reads_entity_allocator() {
        visit(AccessKey::EntityAllocator, false);
    }
    if access.writes_entity_allocator() {
        visit(AccessKey::EntityAllocator, true);
    }
    if access.reads_world_structural_allocation() {
        visit(AccessKey::WorldStructuralAllocation, false);
    }
    if access.writes_world_structural_allocation() {
        visit(AccessKey::WorldStructuralAllocation, true);
    }
}

/// The edge `(i, j)` for every pair `i < j` where either system is exclusive
/// or `Access::conflicts_with` holds between them.
///
/// Two accesses conflict exactly when they share a key that one of them
/// writes, so each system is checked against the earlier users of its own
/// keys only, not against every earlier system.
fn conflict_edges(accesses: &[&Access], exclusive: &[bool]) -> Vec<(usize, usize)> {
    let mut edges = Vec::new();
    let mut users: HashMap<AccessKey, KeyUsers> = HashMap::new();
    let mut barriers: Vec<usize> = Vec::new();
    // `linked[earlier]` is the last later system an edge from `earlier` was
    // written for, so two shared keys give one edge.
    let mut linked = vec![usize::MAX; accesses.len()];

    for (later, access) in accesses.iter().enumerate() {
        if exclusive[later] {
            edges.extend((0..later).map(|earlier| (earlier, later)));
            barriers.push(later);
            continue;
        }
        let mut link = |earlier: usize| {
            if linked[earlier] != later {
                linked[earlier] = later;
                edges.push((earlier, later));
            }
        };
        barriers.iter().copied().for_each(&mut link);
        for_each_key(access, |key, writes| {
            if let Some(found) = users.get(&key) {
                found.writers.iter().copied().for_each(&mut link);
                if writes {
                    found.readers.iter().copied().for_each(&mut link);
                }
            }
        });
        // Registered only after the lookups: an event a system both reads and
        // writes must not link the system to itself.
        for_each_key(access, |key, writes| {
            let found = users.entry(key).or_default();
            if writes {
                found.writers.push(later);
            } else {
                found.readers.push(later);
            }
        });
    }
    edges
}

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
    pub fn build_with_extra_edges(accesses: &[&Access], exclusive: &[bool], extra_edges: &[(usize, usize)]) -> Self {
        assert_eq!(
            accesses.len(),
            exclusive.len(),
            "system access and exclusivity declarations must have equal lengths"
        );
        let mut edges = conflict_edges(accesses, exclusive);
        edges.extend_from_slice(extra_edges);

        let graph = DependencyGraph::new(accesses.len(), edges)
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
