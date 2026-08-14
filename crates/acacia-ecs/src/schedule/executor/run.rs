use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;

use crate::world::World;
use crate::world_access::{debug_access_scope, WorldAccess};

use super::*;

impl PhaseExecutor {
    /// Run all phase nodes and apply deferred commands at each world barrier.
    pub fn run(&mut self, world: &mut World) {
        #[cfg(test)]
        if !self.parallel {
            let _ = self.run_sequential_graph::<false>(world);
            return;
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            let nested_single_worker =
                rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1;
            if !nested_single_worker {
                self.run_parallel_graph(world);
            } else {
                let _ = self.run_sequential_graph::<false>(world);
            }
        }

        #[cfg(target_arch = "wasm32")]
        let _ = self.run_sequential_graph::<false>(world);
    }

    /// Run all systems with per-system timing. Returns (name, duration_us) pairs.
    #[cfg(any(feature = "profiler", test))]
    pub fn run_profiled(&mut self, world: &mut World) -> Vec<(String, f64)> {
        self.run_sequential_graph::<true>(world)
    }

    fn run_sequential_graph<const PROFILED: bool>(
        &mut self,
        world: &mut World,
    ) -> Vec<(String, f64)> {
        let mut timings = Vec::new();
        let mut flush_start = 0;
        for index in 0..self.nodes.len() {
            match self.nodes[index].access_mode {
                AccessMode::Declared => {
                    // SAFETY: the sequential executor runs only this node while
                    // the capability is live and never sends a copy to a worker.
                    let cell = unsafe { WorldAccess::from_world(world) };
                    run_native_node::<PROFILED>(&self.nodes[index], cell, &mut timings);
                }
                AccessMode::WorldExclusive => {
                    flush_commands_range(&self.nodes, world, flush_start, index);
                    run_world_node::<PROFILED>(&self.nodes[index], world, &mut timings);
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
        let mut flush_start = 0;
        let nodes = &self.nodes;

        while completed_count < node_count {
            let barrier = {
                // SAFETY: the capability is derived from the live exclusive borrow
                // held by this call. The dependency graph serializes conflicting
                // projections among nodes in this segment, and the capability and
                // every copy handed to a worker are dead before the segment scope
                // returns and this borrow is reused.
                let cell = unsafe { WorldAccess::from_world(&mut *world) };
                let (sender, receiver) = mpsc::channel();

                rayon::in_place_scope(|scope| {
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
                                    run_native_node::<false>(&nodes[index], cell, &mut Vec::new());
                                    complete_node(index, graph, &mut remaining);
                                    completed_count += 1;
                                    schedule_thread_progress = true;
                                    break;
                                }
                                (
                                    AccessMode::WorldExclusive,
                                    ExecutionPlacement::ScheduleThread,
                                ) => {
                                    assert_eq!(
                                        active_workers, 0,
                                        "world barrier became ready while worker systems were active"
                                    );
                                    scheduled[index] = true;
                                    return Some(index);
                                }
                                (AccessMode::WorldExclusive, ExecutionPlacement::AnyWorker) => {
                                    unreachable!(
                                        "world-exclusive nodes must run on the schedule thread"
                                    )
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
                    None
                })
            };

            let Some(index) = barrier else {
                break;
            };
            flush_commands_range(nodes, world, flush_start, index);
            run_world_node::<false>(&nodes[index], world, &mut Vec::new());
            flush_start = index + 1;
            complete_node(index, graph, &mut remaining);
            completed_count += 1;
        }

        flush_commands_range(nodes, world, flush_start, node_count);
    }
}

fn complete_node(index: usize, graph: &SystemGraph, remaining: &mut [usize]) {
    for &dependent in graph.dependents(index) {
        remaining[dependent] = remaining[dependent]
            .checked_sub(1)
            .expect("system dependency completed more than once");
    }
}

fn run_native_node<const PROFILED: bool>(
    node: &ExecutionNode,
    cell: WorldAccess<'_>,
    timings: &mut Vec<(String, f64)>,
) {
    debug_assert_eq!(node.access_mode, AccessMode::Declared);
    // SAFETY: the executor schedules a node at most once at a time; concurrent
    // invocations operate on distinct nodes and therefore distinct runners.
    let runner = unsafe { &mut *node.runner.get() };
    let NodeRunner::Native(entry) = runner else {
        unreachable!("native execution kind must contain a native system");
    };
    let system = &mut entry.system;
    let name = PROFILED.then(|| system.name().to_string());
    let _debug_scope = debug_access_scope(&node.access);
    let start = PROFILED.then(std::time::Instant::now);
    // SAFETY: the dependency graph runs this node only alongside systems whose
    // declared access does not conflict with `system.access()`.
    unsafe { system.run_unsafe(cell) };
    if let (Some(name), Some(start)) = (name, start) {
        timings.push((name, start.elapsed().as_secs_f64() * 1_000_000.0));
    }
}

fn run_world_node<const PROFILED: bool>(
    node: &ExecutionNode,
    world: &mut World,
    timings: &mut Vec<(String, f64)>,
) {
    debug_assert_eq!(node.access_mode, AccessMode::WorldExclusive);
    // SAFETY: world-exclusive nodes run synchronously on the schedule thread
    // after every worker has completed, so this runner is not aliased.
    let runner = unsafe { &mut *node.runner.get() };
    let NodeRunner::World(system) = runner else {
        unreachable!("world execution kind must contain a world callback");
    };
    let start = PROFILED.then(std::time::Instant::now);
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
            // SAFETY: flushing occurs only at a world barrier or after the
            // sequential run; no node runner is executing concurrently.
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
    cell: WorldAccess<'scope>,
    sender: mpsc::Sender<std::thread::Result<usize>>,
) {
    scope.spawn(move |_| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            run_native_node::<false>(&nodes[index], cell, &mut Vec::new());
            index
        }));
        let _ = sender.send(result);
    });
}
