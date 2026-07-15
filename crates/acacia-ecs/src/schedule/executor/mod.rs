use std::cell::UnsafeCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world::World;

use super::graph::SystemGraph;

mod registry;
mod run;

type ExclusiveSystem = Box<dyn FnMut(&mut World) + Send>;

/// A wrapper around `UnsafeCell` that implements `Sync`.
///
/// # Safety
///
/// The dependency graph guarantees that each cell is accessed by exactly one
/// thread at a time, so no data races can occur.
struct SyncCell<T>(UnsafeCell<T>);

unsafe impl<T> Sync for SyncCell<T> {}
unsafe impl<T: Send> Send for SyncCell<T> {}

impl<T> SyncCell<T> {
    fn new(value: T) -> Self {
        Self(UnsafeCell::new(value))
    }

    fn get(&self) -> *mut T {
        self.0.get()
    }
}

struct SystemEntry {
    system: Box<dyn System>,
    initialized: bool,
}

impl SystemEntry {
    fn new(system: Box<dyn System>) -> Self {
        Self {
            system,
            initialized: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExecutionPlacement {
    AnyWorker,
    ScheduleThread,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScheduleNodeKey {
    namespace: u64,
    value: u64,
}

impl ScheduleNodeKey {
    pub const fn new(namespace: u64, value: u64) -> Self {
        Self { namespace, value }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccessMode {
    Declared,
    WorldExclusive,
}

enum NodeRunner {
    Native(SystemEntry),
    World(ExclusiveSystem),
}

struct ExecutionNode {
    key: Option<ScheduleNodeKey>,
    set_label: String,
    registration_order: usize,
    placement: ExecutionPlacement,
    access_mode: AccessMode,
    access: Access,
    runner: SyncCell<NodeRunner>,
}

/// Executor for systems within a single phase.
///
/// When `parallel` is true (default), non-conflicting systems are dispatched
/// concurrently via rayon. When false, all systems run sequentially (useful
/// for debugging).
pub struct PhaseExecutor {
    nodes: Vec<ExecutionNode>,
    ordering_constraints: Vec<(String, String)>,
    next_registration_order: usize,
    /// Dependency graph built from system access during `initialize()`.
    graph: Option<SystemGraph>,
    /// When true, use rayon-based parallel dispatch. When false, sequential.
    parallel: bool,
}

// SAFETY: Each UnsafeCell<Box<dyn System>> is accessed by exactly one thread
// at a time, guaranteed by the dependency graph. Systems themselves are
// Send + Sync.
unsafe impl Send for PhaseExecutor {}
unsafe impl Sync for PhaseExecutor {}

impl PhaseExecutor {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            ordering_constraints: Vec::new(),
            next_registration_order: 0,
            graph: None,
            parallel: !cfg!(target_arch = "wasm32"),
        }
    }

    /// Set whether to use parallel execution. Default is true.
    pub fn set_parallel(&mut self, parallel: bool) {
        self.parallel = parallel;
    }

    fn set_ordering_edges(&self) -> Vec<(usize, usize)> {
        let mut indices_by_label: HashMap<&str, Vec<usize>> = HashMap::new();
        for (idx, node) in self.nodes.iter().enumerate() {
            indices_by_label
                .entry(node.set_label.as_str())
                .or_default()
                .push(idx);
        }

        let mut edges = Vec::new();
        for (before, after) in &self.ordering_constraints {
            if let (Some(from_indices), Some(to_indices)) = (
                indices_by_label.get(before.as_str()),
                indices_by_label.get(after.as_str()),
            ) {
                for &from in from_indices {
                    for &to in to_indices {
                        if from != to {
                            edges.push((from, to));
                        }
                    }
                }
            }
        }
        edges
    }

    fn apply_ordering(&mut self) {
        if self.nodes.len() < 2 {
            return;
        }

        let n = self.nodes.len();
        let mut in_degree = vec![0usize; n];
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];

        for (before, after) in &self.ordering_constraints {
            for (from, from_node) in self.nodes.iter().enumerate() {
                if from_node.set_label != *before {
                    continue;
                }
                for (to, to_node) in self.nodes.iter().enumerate() {
                    if from == to || to_node.set_label != *after {
                        continue;
                    }
                    if !adj[from].contains(&to) {
                        adj[from].push(to);
                        in_degree[to] += 1;
                    }
                }
            }
        }

        let mut queue: BinaryHeap<Reverse<(u8, usize, usize)>> = BinaryHeap::new();
        for (i, deg) in in_degree.iter().enumerate() {
            if *deg == 0 {
                queue.push(Reverse(self.ordering_key(i)));
            }
        }

        let mut order: Vec<usize> = Vec::with_capacity(n);
        while let Some(Reverse((_, _, idx))) = queue.pop() {
            order.push(idx);
            for &neighbor in &adj[idx] {
                in_degree[neighbor] -= 1;
                if in_degree[neighbor] == 0 {
                    queue.push(Reverse(self.ordering_key(neighbor)));
                }
            }
        }

        assert_eq!(
            order.len(),
            n,
            "cycle detected in system set ordering constraints"
        );

        let mut nodes: Vec<Option<ExecutionNode>> = self.nodes.drain(..).map(Some).collect();
        for idx in order {
            self.nodes.push(
                nodes[idx]
                    .take()
                    .expect("topo-sort emits each execution node once"),
            );
        }
    }

    fn ordering_key(&self, index: usize) -> (u8, usize, usize) {
        let access_priority = match self.nodes[index].access_mode {
            AccessMode::Declared => 0,
            AccessMode::WorldExclusive => 1,
        };
        (access_priority, self.nodes[index].registration_order, index)
    }

    /// Initialize all systems and build the dependency graph.
    pub fn initialize(&mut self, world: &mut World) {
        self.apply_ordering();

        for node in &mut self.nodes {
            let runner = unsafe { &mut *node.runner.get() };
            if let NodeRunner::Native(entry) = runner {
                if !entry.initialized {
                    entry.system.initialize(world);
                    entry.initialized = true;
                }
                node.access = entry.system.access().clone();
            }
        }

        let accesses: Vec<&Access> = self.nodes.iter().map(|node| &node.access).collect();
        let exclusive_flags: Vec<bool> = self
            .nodes
            .iter()
            .map(|node| node.access_mode == AccessMode::WorldExclusive)
            .collect();
        let ordering_edges = self.set_ordering_edges();
        self.graph = Some(SystemGraph::build_with_extra_edges(
            &accesses,
            &exclusive_flags,
            &ordering_edges,
        ));
    }
}

impl Default for PhaseExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
