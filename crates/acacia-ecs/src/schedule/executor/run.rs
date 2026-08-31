use crate::world::World;
use crate::world_access::{debug_access_scope, WorldAccess};

use super::*;

impl PhaseExecutor {
    /// Run all phase nodes and apply deferred commands at each world barrier.
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    pub fn run(&mut self, world: &mut World) {
        #[cfg(test)]
        if !self.parallel {
            let _ = self.run_sequential_graph::<false>(world);
            return;
        }

        let node_count = self
            .graph
            .as_ref()
            .expect("phase executor not initialized")
            .len();
        if node_count == 1 {
            let _ = self.run_sequential_graph::<false>(world);
            return;
        }

        let nested_single_worker =
            rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1;
        if !nested_single_worker {
            self.run_parallel_graph(world);
        } else {
            let _ = self.run_sequential_graph::<false>(world);
        }
    }

    /// Run all phase nodes sequentially when parallel execution is unavailable.
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    pub fn run(&mut self, world: &mut World) {
        let _ = self.run_sequential_graph::<false>(world);
    }

    /// Run all systems with per-system timing. Returns (name, duration_us) pairs.
    #[cfg(any(feature = "profiler", all(test, feature = "std")))]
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
                    let cell = WorldAccess::from_world(world);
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
}

pub(super) fn run_native_node<const PROFILED: bool>(
    node: &ExecutionNode,
    cell: WorldAccess<'_>,
    timings: &mut Vec<(String, f64)>,
) {
    debug_assert_eq!(node.access_mode, AccessMode::Declared);
    let mut runner = lock_runner(node);
    let NodeRunner::Native(entry) = &mut *runner else {
        unreachable!("native execution kind must contain a native system");
    };
    let system = &mut entry.system;
    let name = PROFILED.then(|| system.name().to_string());
    let _debug_scope = debug_access_scope(&node.access);
    let start = PROFILED.then(Stopwatch::start);
    system.run_shared(cell);
    if let (Some(name), Some(start)) = (name, start) {
        timings.push((name, start.elapsed_us()));
    }
}

pub(super) fn run_world_node<const PROFILED: bool>(
    node: &ExecutionNode,
    world: &mut World,
    timings: &mut Vec<(String, f64)>,
) {
    debug_assert_eq!(node.access_mode, AccessMode::WorldExclusive);
    let mut runner = lock_runner(node);
    let NodeRunner::World(system) = &mut *runner else {
        unreachable!("world execution kind must contain a world callback");
    };
    let start = PROFILED.then(Stopwatch::start);
    system(world);
    if let Some(start) = start {
        timings.push(("WorldExclusive".to_string(), start.elapsed_us()));
    }
}

pub(super) fn flush_commands_range(
    nodes: &[ExecutionNode],
    world: &mut World,
    start: usize,
    end: usize,
) {
    let mut flush_indices: Vec<usize> = (start..end)
        .filter(|&index| nodes[index].access_mode == AccessMode::Declared)
        .collect();

    for iteration in 0..8 {
        let mut next_flush_indices = Vec::new();
        for index in flush_indices {
            let mut runner = lock_runner(&nodes[index]);
            let NodeRunner::Native(entry) = &mut *runner else {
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
