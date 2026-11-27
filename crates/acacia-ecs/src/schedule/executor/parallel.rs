use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use alloc::vec::Vec;
use std::sync::mpsc::{self, Receiver, SyncSender};

use crate::world::World;
use crate::world_access::WorldAccess;

use super::run::{flush_commands_range, run_native_node, run_world_node};
use super::*;

type Completion = std::thread::Result<(usize, Option<NodeTiming>, WorkerSpans)>;

/// Profiler spans a worker recorded while running a system, carried back to
/// the schedule thread, whose buffer the frame's profiler drains.
#[cfg(feature = "profiler")]
type WorkerSpans = Vec<acacia_profiler::SpanRecord>;
#[cfg(not(feature = "profiler"))]
type WorkerSpans = ();

/// The schedule thread's frame origin, which workers record spans against.
/// Without the profiler there is none.
type FrameOrigin = Option<std::time::Instant>;

fn frame_origin<const PROFILED: bool>() -> FrameOrigin {
    #[cfg(feature = "profiler")]
    if PROFILED {
        return acacia_profiler::scope::frame_origin();
    }
    None
}

fn run_worker_node<const PROFILED: bool>(
    node: &ExecutionNode,
    cell: WorldAccess<'_>,
    origin: FrameOrigin,
) -> (Option<NodeTiming>, WorkerSpans) {
    #[cfg(feature = "profiler")]
    if PROFILED {
        if let Some(origin) = origin {
            acacia_profiler::scope::set_frame_origin(origin);
        }
        // Spans from unprofiled frames are never collected; drop them so
        // this system's spans travel alone.
        drop(acacia_profiler::scope::take_spans());
    }
    let timing = run_native_node::<PROFILED>(node, cell);
    (timing, take_worker_spans::<PROFILED>(origin))
}

#[cfg(feature = "profiler")]
fn take_worker_spans<const PROFILED: bool>(_origin: FrameOrigin) -> WorkerSpans {
    if PROFILED {
        acacia_profiler::scope::take_spans()
    } else {
        Vec::new()
    }
}

#[cfg(not(feature = "profiler"))]
fn take_worker_spans<const PROFILED: bool>(_origin: FrameOrigin) -> WorkerSpans {}

fn absorb_worker_spans(spans: WorkerSpans) {
    #[cfg(feature = "profiler")]
    if !spans.is_empty() {
        acacia_profiler::scope::append_spans(spans);
    }
    #[cfg(not(feature = "profiler"))]
    let () = spans;
}

pub(super) struct ParallelExecutionScratch {
    remaining: Vec<usize>,
    scheduled: Vec<u8>,
    ready: Vec<usize>,
    sender: SyncSender<Completion>,
    receiver: Receiver<Completion>,
    #[cfg(test)]
    last_local_worker_runs: usize,
    #[cfg(test)]
    last_dispatched_worker_runs: usize,
}

impl ParallelExecutionScratch {
    pub(super) fn new(node_count: usize) -> Self {
        let (sender, receiver) = mpsc::sync_channel(node_count.max(1));
        Self {
            remaining: Vec::with_capacity(node_count),
            scheduled: Vec::with_capacity(node_count),
            ready: Vec::with_capacity(node_count),
            sender,
            receiver,
            #[cfg(test)]
            last_local_worker_runs: 0,
            #[cfg(test)]
            last_dispatched_worker_runs: 0,
        }
    }

    pub(super) fn resize(&mut self, node_count: usize) {
        if self.remaining.capacity() < node_count
            || self.scheduled.capacity() < node_count
            || self.ready.capacity() < node_count
        {
            *self = Self::new(node_count);
        }
    }

    fn reset(&mut self, graph: &SystemGraph) {
        self.remaining.clear();
        self.remaining
            .extend((0..graph.len()).map(|index| graph.in_degree(index)));
        self.scheduled.clear();
        self.scheduled.resize(graph.len(), 0);
        self.ready.clear();
        #[cfg(test)]
        {
            self.last_local_worker_runs = 0;
            self.last_dispatched_worker_runs = 0;
        }
    }

    #[cfg(test)]
    pub(super) fn allocation_ptrs(&self) -> (*const usize, *const u8, *const usize) {
        (
            self.remaining.as_ptr(),
            self.scheduled.as_ptr(),
            self.ready.as_ptr(),
        )
    }

    #[cfg(test)]
    pub(super) fn last_worker_run_counts(&self) -> (usize, usize) {
        (
            self.last_local_worker_runs,
            self.last_dispatched_worker_runs,
        )
    }
}

impl PhaseExecutor {
    pub(super) fn run_parallel_graph<const PROFILED: bool>(
        &mut self,
        world: &mut World,
        timings: &mut Vec<NodeTiming>,
    ) {
        let PhaseExecutor {
            nodes,
            graph,
            parallel_scratch,
            ..
        } = self;
        let graph = graph.as_ref().expect("phase executor not initialized");
        let node_count = graph.len();
        if node_count == 0 {
            return;
        }

        let scratch = parallel_scratch.get_mut();
        scratch.reset(graph);
        let ParallelExecutionScratch {
            remaining,
            scheduled,
            ready,
            sender,
            receiver,
            #[cfg(test)]
            last_local_worker_runs,
            #[cfg(test)]
            last_dispatched_worker_runs,
        } = scratch;
        let mut completed_count = 0;
        let mut active_workers = 0;
        let mut flush_start = 0;
        let origin = frame_origin::<PROFILED>();

        while completed_count < node_count {
            let barrier = {
                let cell = WorldAccess::from_world(&mut *world);

                rayon::in_place_scope(|scope| {
                    while completed_count < node_count {
                        let mut local_node = None;
                        ready.clear();

                        for index in 0..node_count {
                            if scheduled[index] != 0 || remaining[index] != 0 {
                                continue;
                            }

                            match (nodes[index].access_mode, nodes[index].placement) {
                                (AccessMode::Declared, ExecutionPlacement::AnyWorker) => {
                                    ready.push(index);
                                }
                                (AccessMode::Declared, ExecutionPlacement::ScheduleThread) => {
                                    local_node.get_or_insert((index, false));
                                }
                                (
                                    AccessMode::WorldExclusive,
                                    ExecutionPlacement::ScheduleThread,
                                ) => {
                                    assert_eq!(
                                        active_workers, 0,
                                        "world barrier became ready while worker systems were active"
                                    );
                                    scheduled[index] = 1;
                                    return Some(index);
                                }
                                (AccessMode::WorldExclusive, ExecutionPlacement::AnyWorker) => {
                                    unreachable!(
                                        "world-exclusive nodes must run on the schedule thread"
                                    )
                                }
                            }
                        }

                        // Run a worker system here only when it is the whole
                        // frontier and no worker is running. Otherwise a
                        // worker could finish while this thread is busy, and
                        // its dependents would wait for this system to end.
                        if local_node.is_none() && active_workers == 0 && ready.len() == 1 {
                            local_node = ready.pop().map(|index| (index, true));
                        }

                        for index in ready.drain(..) {
                            scheduled[index] = 1;
                            active_workers += 1;
                            #[cfg(test)]
                            {
                                *last_dispatched_worker_runs += 1;
                            }
                            spawn_parallel_node::<PROFILED>(
                                scope,
                                index,
                                nodes,
                                cell,
                                origin,
                                sender.clone(),
                            );
                        }

                        if let Some((index, is_worker)) = local_node {
                            scheduled[index] = 1;
                            if is_worker {
                                #[cfg(test)]
                                {
                                    *last_local_worker_runs += 1;
                                }
                            }
                            timings.extend(run_native_node::<PROFILED>(&nodes[index], cell));
                            complete_node(index, graph, remaining);
                            completed_count += 1;
                            continue;
                        }
                        if active_workers == 0 {
                            panic!("cycle detected in system dependency graph");
                        }

                        let completed = receive_completion(receiver);
                        active_workers -= 1;
                        let completed = match completed {
                            Ok((index, timing, spans)) => {
                                timings.extend(timing);
                                absorb_worker_spans(spans);
                                index
                            }
                            Err(payload) => resume_unwind(payload),
                        };
                        complete_node(completed, graph, remaining);
                        completed_count += 1;
                    }
                    None
                })
            };

            let Some(index) = barrier else {
                break;
            };
            flush_commands_range(nodes, world, flush_start, index);
            timings.extend(run_world_node::<PROFILED>(&nodes[index], world));
            flush_start = index + 1;
            complete_node(index, graph, remaining);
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

fn receive_completion(receiver: &Receiver<Completion>) -> Completion {
    if rayon::current_thread_index().is_none() {
        return receiver
            .recv()
            .expect("worker completion channel disconnected");
    }

    // A schedule installed in a Rayon pool occupies one of its workers.
    // Keep that worker available for queued systems while waiting, so a
    // two-worker pool can actually run two independent systems together.
    loop {
        match receiver.try_recv() {
            Ok(completed) => return completed,
            Err(mpsc::TryRecvError::Disconnected) => {
                panic!("worker completion channel disconnected");
            }
            Err(mpsc::TryRecvError::Empty) => {
                if matches!(rayon::yield_now(), Some(rayon::Yield::Idle)) {
                    std::thread::yield_now();
                }
            }
        }
    }
}

fn spawn_parallel_node<'scope, const PROFILED: bool>(
    scope: &rayon::Scope<'scope>,
    index: usize,
    nodes: &'scope [ExecutionNode],
    cell: WorldAccess<'scope>,
    origin: FrameOrigin,
    sender: SyncSender<Completion>,
) {
    scope.spawn(move |_| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            let (timing, spans) = run_worker_node::<PROFILED>(&nodes[index], cell, origin);
            (index, timing, spans)
        }));
        let _ = sender.send(result);
    });
}
