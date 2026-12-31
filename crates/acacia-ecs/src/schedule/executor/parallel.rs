use alloc::vec::Vec;
use core::time::Duration;

use crate::world::World;
use crate::world_access::WorldAccess;

use super::super::ready::{ReadyExecutor, ReadyRoute, maximum_frontier_width};
use super::run::{flush_commands_range, run_native_node, run_world_node};
use super::{
    AccessMode, ExecutionNode, ExecutionPlacement, FrameOrigin, Instant, NodeTiming, PhaseExecutor, SystemGraph,
};

/// What handing one system to the pool and waiting for it costs the schedule
/// thread. A segment whose systems ran for less than this each, on average,
/// is over sooner on the schedule thread, whatever the number of workers.
pub(super) const SYSTEM_HAND_OFF: Duration = Duration::from_micros(3);

/// Profiler samples (spans, dropped counts, counters, gauges) a worker recorded
/// while running a system, carried back to the schedule thread.
#[cfg(feature = "profiler")]
type WorkerSamples = acacia_profiler::scope::ThreadFrameSamples;
#[cfg(not(feature = "profiler"))]
type WorkerSamples = ();

struct CompletedNode {
    timing: Option<NodeTiming>,
    /// How long the system ran, when the run timed each one.
    work: Duration,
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
    /// Whether two of the segment's nodes can run at once: some are ready
    /// together, and one of them may run on a worker.
    can_overlap: bool,
    /// What handing the segment's systems to the pool costs.
    hand_off: Duration,
    /// How long the segment's systems ran together in the last run of this
    /// plan: none before the first.
    last_work: Option<Duration>,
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
        self.can_overlap = self.max_frontier_width > 1
            && nodes[start..end]
                .iter()
                .any(|node| node.placement == ExecutionPlacement::AnyWorker);
        self.hand_off = SYSTEM_HAND_OFF * u32::try_from(len).expect("segment node count fits in u32");
        self.last_work = None;
    }

    /// Whether the segment runs on the schedule thread alone: when no two of
    /// its nodes can overlap, or when its systems last ran for less than the
    /// pool costs. A segment that has not run goes to the pool, which
    /// measures it.
    fn stays_on_schedule_thread(&self) -> bool {
        !self.can_overlap || self.last_work.is_some_and(|work| work < self.hand_off)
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

    #[cfg(test)]
    pub(super) fn last_work(&mut self, segment: usize) -> &mut Option<Duration> {
        &mut self.segments[segment].last_work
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
        let segment = &mut self.segments[segment_index];
        if segment.start < segment.end {
            let pooled = !segment.stays_on_schedule_thread();
            let frontier_width = if pooled { segment.max_frontier_width } else { 1 };
            self.ready_executor
                .prepare(segment.start..segment.end, &segment.initial_dependencies);
            let mut guard = PanicResetGuard {
                executor: &mut self.ready_executor,
                completed: false,
            };

            // A pooled run times each system, since they overlap; a run on
            // the schedule thread times the segment once, and only when its
            // length decides the next run.
            let segment_started = (!pooled && segment.can_overlap).then(Instant::now);
            {
                let cell = WorldAccess::from_world(&mut *world);
                let start = segment.start;
                guard.executor.execute(
                    &segment.dependents,
                    frontier_width,
                    |local_index| node_route(&nodes[start + local_index]),
                    |node_index, route| {
                        let node = &nodes[node_index];
                        execute_segment_node::<PROFILED>(node, cell, origin, collect_spans, route, pooled)
                    },
                );
            }
            let mut work = if pooled {
                Some(Duration::ZERO)
            } else {
                segment_started.map(|started| started.elapsed())
            };

            for completed in guard.executor.take_results() {
                #[cfg(test)]
                match completed.worker_route {
                    Some(ReadyRoute::Caller) => self.last_local_worker_runs += 1,
                    Some(ReadyRoute::Worker) => self.last_dispatched_worker_runs += 1,
                    None => {}
                }
                work = work.map(|work| work + completed.work);
                timings.extend(completed.timing);
                if let Some(samples) = completed.samples {
                    absorb_worker_samples(samples, collect_spans);
                }
            }
            guard.completed = true;
            segment.last_work = work;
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
    timed: bool,
) -> CompletedNode {
    let started = timed.then(Instant::now);
    let (timing, samples) = match route {
        ReadyRoute::Worker => run_worker_node::<PROFILED>(node, cell, origin, collect_spans),
        ReadyRoute::Caller => (run_native_node::<PROFILED>(node, cell, origin), None),
    };
    CompletedNode {
        timing,
        work: started.map_or(Duration::ZERO, |started| started.elapsed()),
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
