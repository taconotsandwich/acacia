use acacia_core::__private::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use alloc::{vec, vec::Vec};
use std::sync::mpsc;

use crate::world::World;
use crate::world_access::WorldAccess;

use super::run::{flush_commands_range, run_native_node, run_world_node};
use super::*;

impl PhaseExecutor {
    pub(super) fn run_parallel_graph(&mut self, world: &mut World) {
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
                let cell = WorldAccess::from_world(&mut *world);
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
                            Err(payload) => resume_unwind(payload),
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
