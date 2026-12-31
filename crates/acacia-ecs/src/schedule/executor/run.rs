use crate::world::World;
use crate::world_access::{WorldAccess, debug_access_scope};

use super::*;

impl PhaseExecutor {
    /// Run all phase nodes and apply deferred commands at each world barrier.
    pub fn run(&mut self, world: &mut World) {
        let _ = self.execute::<false>(world, None, false);
    }

    /// Run the frame-end nodes alone, in the order [`run`](Self::run) runs
    /// them, for a frame that ends without running this phase. An initialized
    /// phase holds its nodes in that order already.
    pub(crate) fn run_frame_end(&self, world: &mut World) {
        let mut run = |node: &ExecutionNode| {
            if node.frame_end {
                run_world_node::<false>(node, world, None);
            }
        };
        if self.graph.is_some() {
            for node in &self.nodes {
                run(node);
            }
        } else {
            for index in self.execution_order() {
                run(&self.nodes[index]);
            }
        }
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

/// How many times a range of systems is flushed before commands that keep
/// producing commands count as a loop.
const FLUSH_ROUNDS: usize = 8;

pub(super) fn flush_commands_range(nodes: &[ExecutionNode], world: &mut World, start: usize, end: usize) {
    // Only a system that applied commands is flushed again, so a range
    // without commands keeps this empty and allocates nothing.
    let mut flushed: Vec<&ExecutionNode> = Vec::new();
    for node in &nodes[start..end] {
        if flush_node_commands(node, world) {
            flushed.push(node);
        }
    }
    for _ in 1..FLUSH_ROUNDS {
        if flushed.is_empty() {
            return;
        }
        flushed.retain(|node| flush_node_commands(node, world));
    }
    if !flushed.is_empty() {
        panic!("command flush exceeded 8 iterations -- possible infinite loop");
    }
}

/// Apply the commands a declared system queued; true when there were any.
fn flush_node_commands(node: &ExecutionNode, world: &mut World) -> bool {
    if node.access_mode != AccessMode::Declared {
        return false;
    }
    let mut runner = lock_runner(node);
    let NodeRunner::Native(entry) = &mut *runner else {
        return false;
    };
    entry.system.flush_commands(world)
}
