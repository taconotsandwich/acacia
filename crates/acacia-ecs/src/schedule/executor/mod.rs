use std::cell::UnsafeCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;

use crate::query::access::Access;
use crate::system::function_system::System;
use crate::world::World;
use crate::world_cell::{clear_debug_access, set_debug_access, UnsafeWorldCell};

use super::graph::SystemGraph;
use super::set::SystemSet;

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

    /// Add an exclusive system that receives `&mut World` directly.
    pub fn add_exclusive_system(&mut self, system: ExclusiveSystem) {
        self.add_exclusive_system_to_set("", system);
    }

    /// Add an exclusive system to a named set.
    pub fn add_exclusive_system_to_set(&mut self, set_label: &str, system: ExclusiveSystem) {
        self.push_node(
            set_label,
            ExecutionPlacement::ScheduleThread,
            AccessMode::WorldExclusive,
            NodeRunner::World(system),
        );
    }

    /// Add a system to the default (unnamed) set.
    pub fn add_system(&mut self, system: Box<dyn System>) {
        self.add_system_to_set("", system);
    }

    /// Add a system to a named set.
    pub fn add_system_to_set(&mut self, set_label: &str, system: Box<dyn System>) {
        self.push_declared_node(set_label, system, ExecutionPlacement::AnyWorker);
    }

    pub fn add_schedule_thread_system(&mut self, system: Box<dyn System>) {
        self.add_schedule_thread_system_to_set("", system);
    }

    pub fn add_schedule_thread_system_to_set(&mut self, set_label: &str, system: Box<dyn System>) {
        self.push_declared_node(set_label, system, ExecutionPlacement::ScheduleThread);
    }

    fn push_declared_node(
        &mut self,
        set_label: &str,
        system: Box<dyn System>,
        placement: ExecutionPlacement,
    ) {
        self.push_node(
            set_label,
            placement,
            AccessMode::Declared,
            NodeRunner::Native(SystemEntry::new(system)),
        );
    }

    fn push_node(
        &mut self,
        set_label: &str,
        placement: ExecutionPlacement,
        access_mode: AccessMode,
        runner: NodeRunner,
    ) {
        let registration_order = self.next_registration_order;
        self.next_registration_order += 1;
        self.nodes.push(ExecutionNode {
            set_label: set_label.to_string(),
            registration_order,
            placement,
            access_mode,
            access: Access::new(),
            runner: SyncCell::new(runner),
        });
    }

    /// Configure ordering: `before` must run before `after`.
    pub fn configure_set_order(&mut self, before: &str, after: &str) {
        self.ordering_constraints
            .push((before.to_string(), after.to_string()));
    }

    /// Add a system to a typed set.
    pub fn add_system_in_set<S: SystemSet>(&mut self, system: Box<dyn System>) {
        self.add_system_to_set(S::label(), system);
    }

    /// Configure ordering between two typed sets: `Before` runs before `After`.
    pub fn configure_set_order_typed<Before: SystemSet, After: SystemSet>(&mut self) {
        self.configure_set_order(Before::label(), After::label());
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

    /// Run all phase nodes and apply deferred commands at each world barrier.
    pub fn run(&mut self, world: &mut World) {
        let nested_single_worker =
            rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1;
        if self.parallel && !nested_single_worker {
            self.run_parallel_graph(world);
        } else {
            let _ = self.run_sequential_graph(world, false);
        }
    }

    /// Run all systems with per-system timing. Returns (name, duration_us) pairs.
    pub fn run_profiled(&mut self, world: &mut World) -> Vec<(String, f64)> {
        self.run_sequential_graph(world, true)
    }

    fn run_sequential_graph(&mut self, world: &mut World, profiled: bool) -> Vec<(String, f64)> {
        let mut timings = Vec::new();
        let mut flush_start = 0;
        for index in 0..self.nodes.len() {
            match self.nodes[index].access_mode {
                AccessMode::Declared => {
                    let cell = unsafe { UnsafeWorldCell::new(world) };
                    run_native_node(&self.nodes[index], cell, profiled, &mut timings);
                }
                AccessMode::WorldExclusive => {
                    flush_commands_range(&self.nodes, world, flush_start, index);
                    run_world_node(&self.nodes[index], world, profiled, &mut timings);
                    flush_start = index + 1;
                }
            }
        }
        flush_commands_range(&self.nodes, world, flush_start, self.nodes.len());
        timings
    }

    fn run_parallel_graph(&mut self, world: &mut World) {
        let graph = self.graph.as_ref().expect("phase executor not initialized");
        let node_count = graph.len();
        if node_count == 0 {
            return;
        }

        let mut remaining = graph.initial_in_degrees();
        let mut scheduled = vec![false; node_count];
        let mut completed_count = 0;
        let mut active_workers = 0;
        let nodes = &self.nodes;
        let cell = unsafe { UnsafeWorldCell::new(world) };
        let (sender, receiver) = mpsc::channel();

        let flush_start = rayon::in_place_scope(move |scope| {
            let mut flush_start = 0;
            while completed_count < node_count {
                let mut schedule_thread_progress = false;

                for index in 0..node_count {
                    if scheduled[index] || remaining[index] != 0 {
                        continue;
                    }

                    match (nodes[index].access_mode, nodes[index].placement) {
                        (AccessMode::Declared, ExecutionPlacement::AnyWorker) => {
                            scheduled[index] = true;
                            active_workers += 1;
                            spawn_parallel_node(scope, index, nodes, cell, sender.clone());
                        }
                        (AccessMode::Declared, ExecutionPlacement::ScheduleThread) => {
                            scheduled[index] = true;
                            run_native_node(&nodes[index], cell, false, &mut Vec::new());
                            complete_node(index, graph, &mut remaining);
                            completed_count += 1;
                            schedule_thread_progress = true;
                            break;
                        }
                        (AccessMode::WorldExclusive, ExecutionPlacement::ScheduleThread) => {
                            assert_eq!(
                                active_workers, 0,
                                "world barrier became ready while worker systems were active"
                            );
                            scheduled[index] = true;
                            let world = unsafe { cell.world_mut() };
                            flush_commands_range(nodes, world, flush_start, index);
                            run_world_node(&nodes[index], world, false, &mut Vec::new());
                            flush_start = index + 1;
                            complete_node(index, graph, &mut remaining);
                            completed_count += 1;
                            schedule_thread_progress = true;
                            break;
                        }
                        (AccessMode::WorldExclusive, ExecutionPlacement::AnyWorker) => {
                            unreachable!("world-exclusive nodes must run on the schedule thread")
                        }
                    }
                }

                if schedule_thread_progress {
                    continue;
                }
                if active_workers == 0 {
                    panic!("cycle detected in system dependency graph");
                }

                let completed = receiver
                    .recv()
                    .expect("worker completion channel disconnected");
                active_workers -= 1;
                let completed = match completed {
                    Ok(index) => index,
                    Err(payload) => std::panic::resume_unwind(payload),
                };
                complete_node(completed, graph, &mut remaining);
                completed_count += 1;
            }
            flush_start
        });

        flush_commands_range(nodes, unsafe { cell.world_mut() }, flush_start, node_count);
    }
}

fn complete_node(index: usize, graph: &SystemGraph, remaining: &mut [usize]) {
    for &dependent in graph.dependents(index) {
        remaining[dependent] = remaining[dependent]
            .checked_sub(1)
            .expect("system dependency completed more than once");
    }
}

fn run_native_node(
    node: &ExecutionNode,
    cell: UnsafeWorldCell<'_>,
    profiled: bool,
    timings: &mut Vec<(String, f64)>,
) {
    debug_assert_eq!(node.access_mode, AccessMode::Declared);
    let runner = unsafe { &mut *node.runner.get() };
    let NodeRunner::Native(entry) = runner else {
        unreachable!("native execution kind must contain a native system");
    };
    let system = &mut entry.system;
    let name = profiled.then(|| system.name().to_string());
    set_debug_access(system.access());
    let _debug_access = DebugAccessGuard;
    let start = profiled.then(std::time::Instant::now);
    unsafe { system.run_unsafe(cell) };
    if let (Some(name), Some(start)) = (name, start) {
        timings.push((name, start.elapsed().as_secs_f64() * 1_000_000.0));
    }
}

struct DebugAccessGuard;

impl Drop for DebugAccessGuard {
    fn drop(&mut self) {
        clear_debug_access();
    }
}

fn run_world_node(
    node: &ExecutionNode,
    world: &mut World,
    profiled: bool,
    timings: &mut Vec<(String, f64)>,
) {
    debug_assert_eq!(node.access_mode, AccessMode::WorldExclusive);
    let runner = unsafe { &mut *node.runner.get() };
    let NodeRunner::World(system) = runner else {
        unreachable!("world execution kind must contain a world callback");
    };
    let start = profiled.then(std::time::Instant::now);
    system(world);
    if let Some(start) = start {
        timings.push((
            "WorldExclusive".to_string(),
            start.elapsed().as_secs_f64() * 1_000_000.0,
        ));
    }
}

fn flush_commands_range(nodes: &[ExecutionNode], world: &mut World, start: usize, end: usize) {
    let mut flush_indices: Vec<usize> = (start..end)
        .filter(|&index| nodes[index].access_mode == AccessMode::Declared)
        .collect();

    for iteration in 0..8 {
        let mut next_flush_indices = Vec::new();
        for index in flush_indices {
            let runner = unsafe { &mut *nodes[index].runner.get() };
            let NodeRunner::Native(entry) = runner else {
                continue;
            };
            if entry.system.flush_commands(world) {
                next_flush_indices.push(index);
            }
        }
        if next_flush_indices.is_empty() {
            return;
        }
        flush_indices = next_flush_indices;
        if iteration == 7 {
            panic!("command flush exceeded 8 iterations -- possible infinite loop");
        }
    }
}

fn spawn_parallel_node<'scope>(
    scope: &rayon::Scope<'scope>,
    index: usize,
    nodes: &'scope [ExecutionNode],
    cell: UnsafeWorldCell<'scope>,
    sender: mpsc::Sender<std::thread::Result<usize>>,
) {
    scope.spawn(move |_| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            run_native_node(&nodes[index], cell, false, &mut Vec::new());
            index
        }));
        let _ = sender.send(result);
    });
}

impl Default for PhaseExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
