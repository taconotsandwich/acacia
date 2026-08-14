use std::cell::UnsafeCell;
use std::collections::HashMap;

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world::World;
use acacia_core::DependencyGraph;

use super::graph::SystemGraph;

#[forbid(unsafe_code)]
mod registry;
mod run;

type ExclusiveSystem = Box<dyn FnMut(&mut World) + Send>;

/// An executor-owned value whose interior is projected as a raw pointer.
struct SyncCell<T>(UnsafeCell<T>);

// SAFETY: `UnsafeCell` is the sole interior-mutation path and exposes only a
// raw pointer, whose dereference requires exclusive access. `T: Send` permits
// that exclusive access to occur on a different thread.
unsafe impl<T: Send> Sync for SyncCell<T> {}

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
pub struct PhaseExecutor {
    nodes: Vec<ExecutionNode>,
    ordering_constraints: Vec<(String, String)>,
    next_registration_order: usize,
    /// Dependency graph built from system access during `initialize()`.
    graph: Option<SystemGraph>,
    #[cfg(test)]
    parallel: bool,
}

/// Guards field-based auto-trait inference that manual unsafe impls would suppress.
#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
    fn _assert_sync_cell<T: Send>() {
        assert_send_sync::<SyncCell<T>>();
    }
    fn _assert_phase_executor() {
        assert_send_sync::<PhaseExecutor>();
    }
};

impl PhaseExecutor {
    pub fn new() -> Self {
        Self {
            nodes: Vec::new(),
            ordering_constraints: Vec::new(),
            next_registration_order: 0,
            graph: None,
            #[cfg(test)]
            parallel: !cfg!(target_arch = "wasm32"),
        }
    }

    #[cfg(test)]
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
        self.nodes.sort_by_key(|node| {
            let access_priority = match node.access_mode {
                AccessMode::Declared => 0,
                AccessMode::WorldExclusive => 1,
            };
            (access_priority, node.registration_order)
        });
        let graph = DependencyGraph::new(n, self.set_ordering_edges())
            .expect("system set ordering edges must reference registered systems");
        let order = graph
            .topological_order()
            .expect("cycle detected in system set ordering constraints");

        let mut nodes: Vec<Option<ExecutionNode>> = self.nodes.drain(..).map(Some).collect();
        for idx in order {
            self.nodes.push(
                nodes[idx]
                    .take()
                    .expect("topo-sort emits each execution node once"),
            );
        }
    }

    /// Initialize all systems and build the dependency graph.
    pub fn initialize(&mut self, world: &mut World) {
        self.apply_ordering();

        for node in &mut self.nodes {
            // SAFETY: iterating through `&mut self.nodes` gives exclusive access
            // to this node and therefore to its runner.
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
