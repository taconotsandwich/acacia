use acacia_core::__private::collections::HashMap;
use acacia_core::__private::sync::{Mutex, MutexGuard};
use alloc::{boxed::Box, string::String, string::ToString, vec::Vec};

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world::World;
use acacia_core::DependencyGraph;

use super::graph::SystemGraph;

#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
mod parallel;
#[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
use parallel::ParallelExecutionScratch;
mod registry;
mod run;

#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
use std::time::Instant;
#[cfg(all(feature = "std", target_arch = "wasm32"))]
use web_time::Instant;

#[cfg(feature = "std")]
pub(super) type FrameOrigin = Option<Instant>;

#[cfg(not(feature = "std"))]
pub(super) type FrameOrigin = Option<()>;

#[cfg(feature = "std")]
struct Stopwatch(Instant);

#[cfg(feature = "std")]
impl Stopwatch {
    fn start() -> Self {
        Self(Instant::now())
    }

    fn elapsed_us(&self) -> f64 {
        self.0.elapsed().as_secs_f64() * 1_000_000.0
    }

    fn since_us(&self, origin: Instant) -> f64 {
        self.0.saturating_duration_since(origin).as_secs_f64() * 1_000_000.0
    }
}

/// No-`std` timing stub. Every `PROFILED = true` entry point requires `std`,
/// so its elapsed value is unreachable in supported configurations.
#[cfg(not(feature = "std"))]
struct Stopwatch;

#[cfg(not(feature = "std"))]
impl Stopwatch {
    fn start() -> Self {
        Self
    }

    fn elapsed_us(&self) -> f64 {
        0.0
    }

    fn since_us(&self, _origin: ()) -> f64 {
        0.0
    }
}

/// One system's time in a profiled run.
#[derive(Debug)]
pub struct NodeTiming {
    pub name: String,
    pub start_us: f64,
    pub duration_us: f64,
    /// 0 when the system ran outside the rayon pool, on the schedule thread;
    /// otherwise one more than the rayon worker's index.
    pub thread: usize,
    /// Whether the system took the whole world, and so ran as a barrier.
    pub exclusive: bool,
}

type ExclusiveSystem = Box<dyn FnMut(&mut World) + Send>;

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
    /// A world-exclusive callback and the type name its frame timing is
    /// recorded under, as a function system's is.
    World(&'static str, ExclusiveSystem),
}

/// Take a node's runner for the duration of one run, flush or initialize.
/// The executor never runs the same node twice at once, so an unavailable
/// lock is a scheduling bug, not something to wait for.
fn lock_runner(node: &ExecutionNode) -> MutexGuard<'_, NodeRunner> {
    node.runner
        .try_lock()
        .unwrap_or_else(|| panic!("schedule node `{}` is already running", node.set_label))
}

struct ExecutionNode {
    key: Option<ScheduleNodeKey>,
    set_label: String,
    registration_order: usize,
    // The native parallel executor reads placement.
    #[cfg_attr(not(all(feature = "parallel", not(target_arch = "wasm32"))), allow(dead_code))]
    placement: ExecutionPlacement,
    access_mode: AccessMode,
    access: Access,
    runner: Mutex<NodeRunner>,
    /// Whether the node also runs when a frame ends without running this
    /// phase, through [`PhaseExecutor::run_frame_end`].
    frame_end: bool,
}

/// Executor for systems within a single phase.
pub struct PhaseExecutor {
    nodes: Vec<ExecutionNode>,
    ordering_constraints: Vec<(String, String)>,
    next_registration_order: usize,
    /// Dependency graph built from system access during `initialize()`.
    graph: Option<SystemGraph>,
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    parallel_scratch: Mutex<ParallelExecutionScratch>,
    #[cfg(test)]
    // The native std run reads parallel under test.
    #[cfg_attr(not(all(feature = "parallel", not(target_arch = "wasm32"))), allow(dead_code))]
    parallel: bool,
}

#[allow(dead_code)]
const _: () = {
    fn assert_send_sync<T: Send + Sync>() {}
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
            #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
            parallel_scratch: Mutex::new(ParallelExecutionScratch::default()),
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
            indices_by_label.entry(node.set_label.as_str()).or_default().push(idx);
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

    /// The indices of the nodes in the order the phase runs them: declared
    /// systems before exclusive ones, each in registration order, then
    /// reordered as the set ordering constraints require.
    fn execution_order(&self) -> Vec<usize> {
        let n = self.nodes.len();
        let mut by_priority: Vec<usize> = (0..n).collect();
        by_priority.sort_by_key(|&index| {
            let node = &self.nodes[index];
            let access_priority = match node.access_mode {
                AccessMode::Declared => 0,
                AccessMode::WorldExclusive => 1,
            };
            (access_priority, node.registration_order)
        });
        let mut rank_of = alloc::vec![0; n];
        for (rank, &index) in by_priority.iter().enumerate() {
            rank_of[index] = rank;
        }
        let edges = self
            .set_ordering_edges()
            .into_iter()
            .map(|(from, to)| (rank_of[from], rank_of[to]));
        let graph =
            DependencyGraph::new(n, edges).expect("system set ordering edges must reference registered systems");
        graph
            .topological_order()
            .expect("cycle detected in system set ordering constraints")
            .into_iter()
            .map(|rank| by_priority[rank])
            .collect()
    }

    fn apply_ordering(&mut self) {
        if self.nodes.len() < 2 {
            return;
        }

        let order = self.execution_order();
        let mut nodes: Vec<Option<ExecutionNode>> = self.nodes.drain(..).map(Some).collect();
        for idx in order {
            self.nodes
                .push(nodes[idx].take().expect("topo-sort emits each execution node once"));
        }
    }

    /// Initialize all systems and build the dependency graph. Every change to
    /// the nodes or their ordering drops the graph, so a phase that still has
    /// one is already initialized.
    pub fn initialize(&mut self, world: &mut World) {
        if self.graph.is_some() {
            return;
        }
        self.apply_ordering();

        for node in &mut self.nodes {
            let runner = node.runner.get_mut();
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
        let built_graph = SystemGraph::build_with_extra_edges(&accesses, &exclusive_flags, &ordering_edges);
        #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
        self.parallel_scratch.get_mut().prepare(&self.nodes, &built_graph);
        self.graph = Some(built_graph);
    }
}

impl Default for PhaseExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../../tests/schedule/executor/mod.rs"]
mod tests;
