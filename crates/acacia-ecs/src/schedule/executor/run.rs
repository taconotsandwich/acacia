use crate::world::World;
use crate::world_access::{WorldAccess, debug_access_scope};

use super::*;

impl PhaseExecutor {
    /// Run all phase nodes and apply deferred commands at each world barrier.
    pub fn run(&mut self, world: &mut World) {
        let _ = self.execute::<false>(world, None, false);
    }

    /// Run all phase nodes as [`run`](Self::run) does, timing each one.
    #[cfg(any(feature = "profiler", all(test, feature = "std")))]
    pub fn run_profiled(&mut self, world: &mut World) -> Vec<NodeTiming> {
        #[cfg(feature = "profiler")]
        let origin = acacia_profiler::scope::frame_origin();
        #[cfg(not(feature = "profiler"))]
        let origin = None;
        self.execute::<true>(world, origin, true)
    }

    /// Run all phase nodes, recording timings relative to `frame_origin` and optionally merging spans.
    #[cfg(any(feature = "profiler", all(test, feature = "std")))]
    pub(crate) fn run_profiled_from(
        &mut self,
        world: &mut World,
        frame_origin: FrameOrigin,
        collect_spans: bool,
    ) -> Vec<NodeTiming> {
        self.execute::<true>(world, frame_origin, collect_spans)
    }

    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    fn execute<const PROFILED: bool>(
        &mut self,
        world: &mut World,
        frame_origin: FrameOrigin,
        collect_spans: bool,
    ) -> Vec<NodeTiming> {
        #[cfg(test)]
        if !self.parallel {
            return self.run_sequential_graph::<PROFILED>(world, frame_origin);
        }

        let graph = self.graph.as_ref().expect("phase executor not initialized");
        let nested_single_worker = rayon::current_thread_index().is_some() && rayon::current_num_threads() == 1;
        if graph.is_serial() || nested_single_worker {
            return self.run_sequential_graph::<PROFILED>(world, frame_origin);
        }
        let mut timings = Vec::new();
        self.run_parallel_graph::<PROFILED>(world, frame_origin, collect_spans, &mut timings);
        timings
    }

    /// Without parallel execution every phase runs in order on this thread.
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    fn execute<const PROFILED: bool>(
        &mut self,
        world: &mut World,
        frame_origin: FrameOrigin,
        _collect_spans: bool,
    ) -> Vec<NodeTiming> {
        self.run_sequential_graph::<PROFILED>(world, frame_origin)
    }

    fn run_sequential_graph<const PROFILED: bool>(
        &mut self,
        world: &mut World,
        frame_origin: FrameOrigin,
    ) -> Vec<NodeTiming> {
        let mut timings = Vec::new();
        let mut flush_start = 0;
        for index in 0..self.nodes.len() {
            match self.nodes[index].access_mode {
                AccessMode::Declared => {
                    let cell = WorldAccess::from_world(world);
                    timings.extend(run_native_node::<PROFILED>(&self.nodes[index], cell, frame_origin));
                }
                AccessMode::WorldExclusive => {
                    flush_commands_range(&self.nodes, world, flush_start, index);
                    timings.extend(run_world_node::<PROFILED>(&self.nodes[index], world, frame_origin));
                    flush_start = index + 1;
                }
            }
        }
        flush_commands_range(&self.nodes, world, flush_start, self.nodes.len());
        timings
    }
}

/// The thread a timed system ran on: 0 outside the rayon pool, where the
/// schedule thread is, and one more than the worker's index inside it.
fn current_thread() -> usize {
    #[cfg(all(feature = "parallel", not(target_arch = "wasm32")))]
    {
        rayon::current_thread_index().map_or(0, |index| index + 1)
    }
    #[cfg(not(all(feature = "parallel", not(target_arch = "wasm32"))))]
    {
        0
    }
}

pub(super) fn run_native_node<const PROFILED: bool>(
    node: &ExecutionNode,
    cell: WorldAccess<'_>,
    frame_origin: FrameOrigin,
) -> Option<NodeTiming> {
    debug_assert_eq!(node.access_mode, AccessMode::Declared);
    let mut runner = lock_runner(node);
    let NodeRunner::Native(entry) = &mut *runner else {
        unreachable!("native execution kind must contain a native system");
    };
    let system = &mut entry.system;
    let _debug_scope = debug_access_scope(&node.access);
    let start = PROFILED.then(Stopwatch::start);
    system.run_shared(cell);
    start.map(|start| NodeTiming {
        start_us: frame_origin.map_or(0.0, |origin| start.since_us(origin)),
        duration_us: start.elapsed_us(),
        name: system.name().to_string(),
        thread: current_thread(),
        exclusive: false,
    })
}

pub(super) fn run_world_node<const PROFILED: bool>(
    node: &ExecutionNode,
    world: &mut World,
    frame_origin: FrameOrigin,
) -> Option<NodeTiming> {
    debug_assert_eq!(node.access_mode, AccessMode::WorldExclusive);
    let mut runner = lock_runner(node);
    let NodeRunner::World(name, system) = &mut *runner else {
        unreachable!("world execution kind must contain a world callback");
    };
    let start = PROFILED.then(Stopwatch::start);
    system(world);
    start.map(|start| NodeTiming {
        start_us: frame_origin.map_or(0.0, |origin| start.since_us(origin)),
        duration_us: start.elapsed_us(),
        name: name.to_string(),
        thread: current_thread(),
        exclusive: true,
    })
}

pub(super) fn flush_commands_range(nodes: &[ExecutionNode], world: &mut World, start: usize, end: usize) {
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
