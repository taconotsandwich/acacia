use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::time::Instant;

use acacia_asset::{ImportProgressSink, ImportProgressUpdate};
use acacia_core::DependencyGraph;
use acacia_import_protocol::ImportFailure;

use super::operations::PlannedImportReadiness;
use super::planning::ImportBatchPlan;
use super::resolution::ResolvedImport;
use super::{
    ImportActionTiming, ImportBatchAction, ImportBatchActionCompletion, ImportBatchProgress,
    ImportBatchProgressReporter, ImportBatchRun, ImportOptions, ImportOutcome, ImportPipeline, ImportReport,
};

struct ExecutionCompletion {
    node: usize,
    action: ImportBatchAction,
    result: Result<ResolvedImport, ImportFailure>,
}

enum ExecutionEvent {
    Advanced {
        action: ImportBatchAction,
        update: ImportProgressUpdate,
    },
    Finished(Box<ExecutionCompletion>),
}

struct ExecutionProgressSink {
    action: ImportBatchAction,
    sender: mpsc::Sender<ExecutionEvent>,
    cancellation: super::ImportBatchCancellation,
}

impl ImportProgressSink for ExecutionProgressSink {
    fn report(&mut self, update: ImportProgressUpdate) {
        let _ = self.sender.send(ExecutionEvent::Advanced {
            action: self.action.clone(),
            update,
        });
    }

    fn is_cancelled(&self) -> bool {
        self.cancellation.is_cancelled()
    }
}

/// The scheduler's run state over one batch graph: how many dependencies each
/// node is still waiting on, which nodes may start now, and what the finished
/// ones produced.
struct ScheduleState<'a> {
    graph: &'a DependencyGraph,
    remaining: Vec<usize>,
    ready: BinaryHeap<Reverse<usize>>,
    outcomes: Vec<Option<ImportOutcome>>,
    timings: Vec<Option<ImportActionTiming>>,
    completed: usize,
}

impl<'a> ScheduleState<'a> {
    fn new(graph: &'a DependencyGraph) -> Self {
        let remaining = graph.initial_in_degrees();
        let ready = remaining
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, count)| *count == 0)
            .map(|(node, _)| Reverse(node))
            .collect();
        Self {
            graph,
            remaining,
            ready,
            outcomes: (0..graph.len()).map(|_| None).collect(),
            timings: (0..graph.len()).map(|_| None).collect(),
            completed: 0,
        }
    }

    fn is_finished(&self) -> bool {
        self.completed == self.graph.len()
    }

    fn mark_completed(
        &mut self,
        node: usize,
        action: ImportBatchAction,
        outcome: ImportOutcome,
        timing: ImportActionTiming,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) {
        let completion = if outcome.executed {
            ImportBatchActionCompletion::Executed
        } else {
            ImportBatchActionCompletion::Skipped
        };
        assert!(self.outcomes[node].replace(outcome).is_none());
        assert!(self.timings[node].replace(timing).is_none());
        for &dependent in self.graph.dependents(node) {
            self.remaining[dependent] = self.remaining[dependent]
                .checked_sub(1)
                .expect("dependency graph counts each edge exactly once");
            if self.remaining[dependent] == 0 {
                self.ready.push(Reverse(dependent));
            }
        }
        self.completed += 1;
        reporter.emit(ImportBatchProgress::ActionCompleted {
            action,
            completed: self.completed,
            total: self.graph.len(),
            completion,
        });
    }
}

impl ImportPipeline {
    pub(super) fn execute_import_batch(
        &mut self,
        plan: ImportBatchPlan,
        options: ImportOptions,
        reporter: &mut ImportBatchProgressReporter<'_>,
    ) -> Result<ImportBatchRun, ImportFailure> {
        let (mut actions, graph) = plan.into_schedule_parts();
        let order = graph
            .topological_order()
            .expect("validated import batch graph must remain acyclic");

        let mut state = ScheduleState::new(&graph);
        let mut node_started_at = vec![None; graph.len()];
        let mut active = 0usize;
        let capacity = self.importer_registry.worker_capacity();
        let (sender, receiver) = mpsc::channel::<ExecutionEvent>();
        let mut failures = Vec::<(usize, ImportFailure)>::new();
        let mut cancelled = false;

        std::thread::scope(|scope| {
            loop {
                if failures.is_empty() && reporter.is_cancelled() {
                    cancelled = true;
                }
                while failures.is_empty() && !cancelled && active < capacity {
                    let Some(Reverse(node)) = state.ready.pop() else {
                        break;
                    };
                    let planned = actions[node].take().expect("each ready import action is admitted once");
                    let action = planned.progress_action(node);
                    reporter.emit(ImportBatchProgress::ActionStarted { action: action.clone() });
                    if reporter.is_cancelled() {
                        cancelled = true;
                        continue;
                    }
                    let node_started = Instant::now();
                    match self.prepare_planned_import(planned, options.clone()) {
                        Ok(PlannedImportReadiness::Complete { outcome, output_bytes }) => {
                            if reporter.is_cancelled() {
                                cancelled = true;
                                continue;
                            }
                            let timing = ImportActionTiming {
                                source_path: outcome.source_path.clone(),
                                importer_id: outcome.importer_id.clone(),
                                duration_ms: node_started.elapsed().as_secs_f64() * 1000.0,
                                output_bytes,
                                cache_hit: false,
                            };
                            state.mark_completed(node, action, outcome, timing, reporter);
                        }
                        Ok(PlannedImportReadiness::Execute(pending)) => {
                            if reporter.is_cancelled() {
                                cancelled = true;
                                continue;
                            }
                            node_started_at[node] = Some(node_started);
                            let importer_registry = self.importer_registry.clone();
                            let sender = sender.clone();
                            let cancellation = reporter.cancellation();
                            let panic_failure = pending.task_panic_failure();
                            scope.spawn(move || {
                                let mut progress = ExecutionProgressSink {
                                    action: action.clone(),
                                    sender,
                                    cancellation,
                                };
                                let result =
                                    catch_unwind(AssertUnwindSafe(|| pending.run(&importer_registry, &mut progress)))
                                        .unwrap_or(Err(panic_failure));
                                let _ = progress
                                    .sender
                                    .send(ExecutionEvent::Finished(Box::new(ExecutionCompletion {
                                        node,
                                        action,
                                        result,
                                    })));
                            });
                            active += 1;
                        }
                        Err(error) => {
                            failures.push((node, error));
                        }
                    }
                }

                if state.is_finished() || ((!failures.is_empty() || cancelled) && active == 0) {
                    break;
                }
                assert!(active != 0, "validated import batch graph must expose a ready action");

                let event = receiver
                    .recv()
                    .expect("every active import execution task reports events until completion");
                let completion = match event {
                    ExecutionEvent::Advanced { action, update } => {
                        if failures.is_empty() && !cancelled {
                            reporter.action_sink(&action).report(update);
                        }
                        continue;
                    }
                    ExecutionEvent::Finished(completion) => *completion,
                };
                active -= 1;
                if failures.is_empty() && !cancelled && reporter.is_cancelled() {
                    cancelled = true;
                }
                if failures.is_empty() && !cancelled {
                    match completion.result {
                        Ok(resolved) => {
                            let output_bytes = resolved.output_bytes;
                            let cache_hit = resolved.cache_hit;
                            let pub_started = Instant::now();
                            let publish_result = self.publish_resolved_import(resolved);
                            self.active_batch.publish_ns = self
                                .active_batch
                                .publish_ns
                                .saturating_add(pub_started.elapsed().as_nanos() as u64);
                            match publish_result {
                                Ok(outcome) => {
                                    let duration_ms = node_started_at[completion.node]
                                        .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0);
                                    let timing = ImportActionTiming {
                                        source_path: outcome.source_path.clone(),
                                        importer_id: outcome.importer_id.clone(),
                                        duration_ms,
                                        output_bytes,
                                        cache_hit,
                                    };
                                    state.mark_completed(completion.node, completion.action, outcome, timing, reporter);
                                }
                                Err(error) => failures.push((completion.node, error)),
                            }
                        }
                        Err(error) => failures.push((completion.node, error)),
                    }
                } else if !cancelled && let Err(error) = completion.result {
                    failures.push((completion.node, error));
                }
            }
        });

        if !failures.is_empty() {
            return Err(failures
                .into_iter()
                .next()
                .expect("nonempty failures have a first entry")
                .1);
        }
        if cancelled {
            return Ok(ImportBatchRun::Cancelled);
        }

        let mut outcomes = Vec::with_capacity(order.len());
        let mut action_timings = Vec::with_capacity(order.len());
        for node in order {
            outcomes.push(
                state.outcomes[node]
                    .take()
                    .expect("every scheduled import produces one outcome"),
            );
            action_timings.push(
                state.timings[node]
                    .take()
                    .expect("every scheduled import produces one timing"),
            );
        }
        let executed_count = outcomes.iter().filter(|outcome| outcome.executed).count();
        let skipped_count = outcomes.len() - executed_count;
        let total_spawns = self.importer_registry.worker_spawn_count();
        let worker_spawns = total_spawns.saturating_sub(self.reported_worker_spawns);
        self.reported_worker_spawns = total_spawns;
        let action_cache = self
            .action_cache
            .as_deref()
            .map(|cache| cache.stats().delta_since(&self.active_batch.cache_before))
            .unwrap_or_default();
        let total_ms = self
            .active_batch
            .started
            .map_or(0.0, |started| started.elapsed().as_secs_f64() * 1000.0);
        self.last_report = ImportReport {
            target: format!("{}-{}", self.target.platform(), self.target.role().as_str()),
            total_ms,
            planning_ms: self.active_batch.planning_ms,
            publish_ms: self.active_batch.publish_ns as f64 / 1_000_000.0,
            executed_count,
            skipped_count,
            worker_spawns,
            action_cache,
            actions: action_timings,
        };

        Ok(ImportBatchRun::Completed(outcomes))
    }
}
