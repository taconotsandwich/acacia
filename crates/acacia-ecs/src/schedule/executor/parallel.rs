use alloc::vec::Vec;

use crate::world::World;
use crate::world_access::WorldAccess;

use super::super::ready::{ReadyExecutor, ReadyRoute, maximum_frontier_width};
use super::run::{flush_commands_range, run_native_node, run_world_node};
use super::{AccessMode, ExecutionNode, ExecutionPlacement, FrameOrigin, NodeTiming, PhaseExecutor, SystemGraph};

/// Profiler samples (spans, dropped counts, counters, gauges) a worker recorded
/// while running a system, carried back to the schedule thread.
#[cfg(feature = "profiler")]
type WorkerSamples = acacia_profiler::scope::ThreadFrameSamples;
#[cfg(not(feature = "profiler"))]
type WorkerSamples = ();

struct CompletedNode {
    timing: Option<NodeTiming>,
    samples: Option<WorkerSamples>,
    #[cfg(test)]
    worker_route: Option<ReadyRoute>,
}

#[derive(Default)]
struct SegmentPlan {
    start: usize,
    end: usize,
    barrier: Option<usize>,
    initial_dependencies: Vec<u32>,
    dependents: Vec<Vec<usize>>,
    max_frontier_width: usize,
}

impl SegmentPlan {
    fn populate(
        &mut self,
        nodes: &[ExecutionNode],
        graph: &SystemGraph,
        start: usize,
        end: usize,
        barrier: Option<usize>,
    ) {
        debug_assert!(start <= end);
        if let Some(barrier_index) = barrier {
            debug_assert_eq!(end, barrier_index);
            debug_assert_eq!(nodes[barrier_index].access_mode, AccessMode::WorldExclusive);
            debug_assert_eq!(
                nodes[barrier_index].placement,
                ExecutionPlacement::ScheduleThread,
                "world-exclusive nodes must run on the schedule thread"
            );
            debug_assert_eq!(
                graph.in_degree(barrier_index),
                barrier_index,
                "world-exclusive barrier {barrier_index} must depend on all earlier nodes"
            );
            debug_assert_eq!(
                graph.dependents(barrier_index).len(),
                nodes.len() - 1 - barrier_index,
                "world-exclusive barrier {barrier_index} must precede all later nodes"
            );
        }

        let len = end - start;
        self.start = start;
        self.end = end;
        self.barrier = barrier;
        self.initial_dependencies.clear();
        if self.initial_dependencies.capacity() < len {
            self.initial_dependencies
                .reserve(len - self.initial_dependencies.capacity());
        }
        self.dependents.truncate(len);
        while self.dependents.len() < len {
            self.dependents.push(Vec::new());
        }

        for local_index in 0..len {
            let global_index = start + local_index;
            debug_assert_eq!(nodes[global_index].access_mode, AccessMode::Declared);
            debug_assert!(
                graph.dependencies(global_index).iter().all(|&dep| dep < global_index),
                "segment node {global_index} depends on a later node"
            );
            debug_assert!(
                graph.dependents(global_index).iter().all(|&dep| dep > global_index),
                "segment node {global_index} precedes an earlier node"
            );

            let intra_dependencies = graph
                .dependencies(global_index)
                .iter()
                .filter(|&&dep| dep >= start)
                .count();
            self.initial_dependencies
                .push(u32::try_from(intra_dependencies).expect("segment node dependency count fits in u32"));

            let local_dependents = &mut self.dependents[local_index];
            local_dependents.clear();
            local_dependents.extend(
                graph
                    .dependents(global_index)
                    .iter()
                    .copied()
                    .filter(|&dep| dep < end)
                    .map(|dep| dep - start),
            );
        }

        self.max_frontier_width = maximum_frontier_width(&self.initial_dependencies, &self.dependents);
    }
}

#[derive(Default)]
pub(super) struct ParallelExecutionScratch {
    segments: Vec<SegmentPlan>,
    ready_executor: ReadyExecutor<usize, CompletedNode>,
    #[cfg(test)]
    last_local_worker_runs: usize,
    #[cfg(test)]
    last_dispatched_worker_runs: usize,
}

impl ParallelExecutionScratch {
    pub(super) fn prepare(&mut self, nodes: &[ExecutionNode], graph: &SystemGraph) {
        let node_count = nodes.len();
        debug_assert_eq!(node_count, graph.len());

        let mut segment_count = 0usize;
        let mut start = 0usize;
        for (index, node) in nodes.iter().enumerate() {
            if node.access_mode == AccessMode::WorldExclusive {
                if self.segments.len() == segment_count {
                    self.segments.push(SegmentPlan::default());
                }
                self.segments[segment_count].populate(nodes, graph, start, index, Some(index));
                segment_count += 1;
                start = index + 1;
            }
        }
        if start < node_count {
            if self.segments.len() == segment_count {
                self.segments.push(SegmentPlan::default());
            }
            self.segments[segment_count].populate(nodes, graph, start, node_count, None);
            segment_count += 1;
        }
        self.segments.truncate(segment_count);

        debug_assert_eq!(
            self.segments
                .last()
                .map_or(0, |segment| segment.barrier.map_or(segment.end, |barrier| barrier + 1)),
            node_count,
            "compiled segments must partition every phase node"
        );
    }

    fn reset_run_counts(&mut self) {
        #[cfg(test)]
        {
            self.last_local_worker_runs = 0;
            self.last_dispatched_worker_runs = 0;
        }
    }

    #[cfg(test)]
    pub(super) fn allocation_ptrs(&self) -> (*const (), (*const (), *const (), *const (), *const usize)) {
        (self.segments.as_ptr().cast(), self.ready_executor.allocation_ptrs())
    }

    #[cfg(test)]
    pub(super) fn last_worker_run_counts(&self) -> (usize, usize) {
        (self.last_local_worker_runs, self.last_dispatched_worker_runs)
    }
}

struct PanicResetGuard<'a> {
    executor: &'a mut ReadyExecutor<usize, CompletedNode>,
    completed: bool,
}

impl Drop for PanicResetGuard<'_> {
    fn drop(&mut self) {
        if !self.completed {
            *self.executor = ReadyExecutor::default();
        }
    }
}

impl PhaseExecutor {
    pub(super) fn run_parallel_graph<const PROFILED: bool>(
        &mut self,
        world: &mut World,
        frame_origin: FrameOrigin,
        collect_spans: bool,
        timings: &mut Vec<NodeTiming>,
    ) {
        let PhaseExecutor {
            nodes,
            graph,
            parallel_scratch,
            ..
        } = self;
        let node_count = graph.as_ref().expect("phase executor not initialized").len();
        if node_count == 0 {
            return;
        }

        let scratch = parallel_scratch.get_mut();
        scratch.reset_run_counts();
        let origin = resolve_frame_origin::<PROFILED>(frame_origin);

        debug_assert_eq!(
            scratch
                .segments
                .last()
                .map_or(0, |segment| segment.barrier.map_or(segment.end, |barrier| barrier + 1)),
            node_count,
            "segment plan must cover the entire phase"
        );

        let segment_count = scratch.segments.len();
        for segment_index in 0..segment_count {
            scratch.run_segment::<PROFILED>(nodes, segment_index, world, origin, collect_spans, timings);
        }
    }
}

impl ParallelExecutionScratch {
    fn run_segment<const PROFILED: bool>(
        &mut self,
        nodes: &[ExecutionNode],
        segment_index: usize,
        world: &mut World,
        origin: FrameOrigin,
        collect_spans: bool,
        timings: &mut Vec<NodeTiming>,
    ) {
        let segment = &self.segments[segment_index];
        if segment.start < segment.end {
            self.ready_executor
                .prepare(segment.start..segment.end, &segment.initial_dependencies);
            let mut guard = PanicResetGuard {
                executor: &mut self.ready_executor,
                completed: false,
            };

            {
                let cell = WorldAccess::from_world(&mut *world);
                guard.executor.execute(
                    &segment.dependents,
                    segment.max_frontier_width,
                    |local_index| node_route(&nodes[segment.start + local_index]),
                    |node_index, route| {
                        execute_segment_node::<PROFILED>(&nodes[node_index], cell, origin, collect_spans, route)
                    },
                );
            }

            for completed in guard.executor.take_results() {
                #[cfg(test)]
                match completed.worker_route {
                    Some(ReadyRoute::Caller) => self.last_local_worker_runs += 1,
                    Some(ReadyRoute::Worker) => self.last_dispatched_worker_runs += 1,
                    None => {}
                }
                timings.extend(completed.timing);
                if let Some(samples) = completed.samples {
                    absorb_worker_samples(samples, collect_spans);
                }
            }
            guard.completed = true;
            flush_commands_range(nodes, world, segment.start, segment.end);
        }

        if let Some(barrier) = segment.barrier {
            debug_assert_eq!(nodes[barrier].access_mode, AccessMode::WorldExclusive);
            timings.extend(run_world_node::<PROFILED>(&nodes[barrier], world, origin));
        }
    }
}

fn node_route(node: &ExecutionNode) -> ReadyRoute {
    debug_assert_eq!(node.access_mode, AccessMode::Declared);
    match node.placement {
        ExecutionPlacement::AnyWorker => ReadyRoute::Worker,
        ExecutionPlacement::ScheduleThread => ReadyRoute::Caller,
    }
}

fn execute_segment_node<const PROFILED: bool>(
    node: &ExecutionNode,
    cell: WorldAccess<'_>,
    origin: FrameOrigin,
    collect_spans: bool,
    route: ReadyRoute,
) -> CompletedNode {
    let (timing, samples) = match route {
        ReadyRoute::Worker => run_worker_node::<PROFILED>(node, cell, origin, collect_spans),
        ReadyRoute::Caller => (run_native_node::<PROFILED>(node, cell, origin), None),
    };
    CompletedNode {
        timing,
        samples,
        #[cfg(test)]
        worker_route: (node.placement == ExecutionPlacement::AnyWorker).then_some(route),
    }
}

fn resolve_frame_origin<const PROFILED: bool>(frame_origin: FrameOrigin) -> FrameOrigin {
    #[cfg(feature = "profiler")]
    if PROFILED {
        return frame_origin.or_else(acacia_profiler::scope::frame_origin);
    }
    #[cfg(not(feature = "profiler"))]
    let _ = frame_origin;
    None
}

fn run_worker_node<const PROFILED: bool>(
    node: &ExecutionNode,
    cell: WorldAccess<'_>,
    origin: FrameOrigin,
    collect_spans: bool,
) -> (Option<NodeTiming>, Option<WorkerSamples>) {
    #[cfg(feature = "profiler")]
    if PROFILED && collect_spans {
        if let Some(origin) = origin {
            acacia_profiler::scope::set_frame_origin(origin);
        }
        // Samples from unprofiled frames or lower detail levels are discarded
        // so this system's samples travel alone.
        drop(acacia_profiler::scope::take_thread_samples());
    }
    let timing = run_native_node::<PROFILED>(node, cell, origin);
    (timing, take_worker_samples::<PROFILED>(collect_spans))
}

#[cfg(feature = "profiler")]
fn take_worker_samples<const PROFILED: bool>(collect_spans: bool) -> Option<WorkerSamples> {
    (PROFILED && collect_spans).then(acacia_profiler::scope::take_thread_samples)
}

#[cfg(not(feature = "profiler"))]
fn take_worker_samples<const PROFILED: bool>(_collect_spans: bool) -> Option<WorkerSamples> {
    None
}

fn absorb_worker_samples(samples: WorkerSamples, collect_spans: bool) {
    #[cfg(feature = "profiler")]
    if collect_spans {
        acacia_profiler::scope::append_thread_samples(samples);
    }
    #[cfg(not(feature = "profiler"))]
    let ((), _) = (samples, collect_spans);
}
