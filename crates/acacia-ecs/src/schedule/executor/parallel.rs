use acacia_core::__private::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use alloc::vec::Vec;
use std::sync::mpsc::{self, Receiver, SyncSender};

use crate::world::World;
use crate::world_access::WorldAccess;

use super::run::{flush_commands_range, run_native_node, run_world_node};
use super::*;

type Completion = std::thread::Result<(usize, Option<NodeTiming>)>;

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

                        let completed = receiver
                            .recv()
                            .expect("worker completion channel disconnected");
                        active_workers -= 1;
                        let completed = match completed {
                            Ok((index, timing)) => {
                                timings.extend(timing);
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

fn spawn_parallel_node<'scope, const PROFILED: bool>(
    scope: &rayon::Scope<'scope>,
    index: usize,
    nodes: &'scope [ExecutionNode],
    cell: WorldAccess<'scope>,
    sender: SyncSender<Completion>,
) {
    scope.spawn(move |_| {
        let result = catch_unwind(AssertUnwindSafe(|| {
            (index, run_native_node::<PROFILED>(&nodes[index], cell))
        }));
        let _ = sender.send(result);
    });
}
