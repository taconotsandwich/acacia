use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;

use acacia_core::DependencyGraph;
use acacia_import_protocol::ImportFailure;

use super::operations::PlannedImportReadiness;
use super::planning::ImportBatchPlan;
use super::resolution::ResolvedImport;
use super::{
    ImportBatchAction, ImportBatchActionCompletion, ImportBatchProgress,
    ImportBatchProgressReporter, ImportBatchRun, ImportOptions, ImportOutcome, ImportPipeline,
};

struct ExecutionCompletion {
    node: usize,
    action: ImportBatchAction,
    result: Result<ResolvedImport, ImportFailure>,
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

        let mut remaining = graph.initial_prerequisite_counts();
        let mut ready = BinaryHeap::new();
        for (node, count) in remaining.iter().copied().enumerate() {
            if count == 0 {
                ready.push(Reverse(node));
            }
        }

        let mut outcomes = (0..graph.len()).map(|_| None).collect::<Vec<_>>();
        let mut completed = 0usize;
        let mut active = 0usize;
        let capacity = self.importer_registry.worker_capacity();
        let (sender, receiver) = mpsc::channel::<ExecutionCompletion>();
        let mut failures = Vec::<(usize, ImportFailure)>::new();
        let mut cancelled = false;

        std::thread::scope(|scope| loop {
            if failures.is_empty() && reporter.is_cancelled() {
                cancelled = true;
            }
            while failures.is_empty() && !cancelled && active < capacity {
                let Some(Reverse(node)) = ready.pop() else {
                    break;
                };
                let planned = actions[node]
                    .take()
                    .expect("each ready import action is admitted once");
                let action = planned.progress_action(node);
                reporter.emit(ImportBatchProgress::ActionStarted {
                    action: action.clone(),
                });
                if reporter.is_cancelled() {
                    cancelled = true;
                    continue;
                }
                match self.prepare_planned_import(planned, options.clone()) {
                    Ok(PlannedImportReadiness::Complete(outcome)) => {
                        if reporter.is_cancelled() {
                            cancelled = true;
                            continue;
                        }
                        mark_completed(
                            node,
                            action,
                            outcome,
                            &graph,
                            &mut remaining,
                            &mut ready,
                            &mut outcomes,
                            &mut completed,
                            reporter,
                        );
                    }
                    Ok(PlannedImportReadiness::Execute(pending)) => {
                        if reporter.is_cancelled() {
                            cancelled = true;
                            continue;
                        }
                        let importer_registry = self.importer_registry.clone();
                        let sender = sender.clone();
                        let panic_failure = pending.task_panic_failure();
                        scope.spawn(move || {
                            let result =
                                catch_unwind(AssertUnwindSafe(|| pending.run(&importer_registry)))
                                    .unwrap_or(Err(panic_failure));
                            let _ = sender.send(ExecutionCompletion {
                                node,
                                action,
                                result,
                            });
                        });
                        active += 1;
                    }
                    Err(error) => {
                        failures.push((node, error));
                    }
                }
            }

            if completed == graph.len() || ((!failures.is_empty() || cancelled) && active == 0) {
                break;
            }
            assert!(
                active != 0,
                "validated import batch graph must expose a ready action"
            );

            let completion = receiver
                .recv()
                .expect("every active import execution task reports completion");
            active -= 1;
            if failures.is_empty() && !cancelled && reporter.is_cancelled() {
                cancelled = true;
            }
            if failures.is_empty() && !cancelled {
                match completion.result {
                    Ok(resolved) => match self.publish_resolved_import(resolved) {
                        Ok(outcome) => {
                            mark_completed(
                                completion.node,
                                completion.action,
                                outcome,
                                &graph,
                                &mut remaining,
                                &mut ready,
                                &mut outcomes,
                                &mut completed,
                                reporter,
                            );
                        }
                        Err(error) => failures.push((completion.node, error)),
                    },
                    Err(error) => failures.push((completion.node, error)),
                }
            } else if !cancelled {
                if let Err(error) = completion.result {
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

        Ok(ImportBatchRun::Completed(
            order
                .into_iter()
                .map(|node| {
                    outcomes[node]
                        .take()
                        .expect("every scheduled import produces one outcome")
                })
                .collect(),
        ))
    }
}

fn mark_completed(
    node: usize,
    action: ImportBatchAction,
    outcome: ImportOutcome,
    graph: &DependencyGraph,
    remaining: &mut [usize],
    ready: &mut BinaryHeap<Reverse<usize>>,
    outcomes: &mut [Option<ImportOutcome>],
    completed: &mut usize,
    reporter: &mut ImportBatchProgressReporter<'_>,
) {
    let completion = if outcome.executed {
        ImportBatchActionCompletion::Executed
    } else {
        ImportBatchActionCompletion::Skipped
    };
    assert!(outcomes[node].replace(outcome).is_none());
    for &dependent in graph.dependents(node) {
        remaining[dependent] = remaining[dependent]
            .checked_sub(1)
            .expect("dependency graph counts each edge exactly once");
        if remaining[dependent] == 0 {
            ready.push(Reverse(dependent));
        }
    }
    *completed += 1;
    reporter.emit(ImportBatchProgress::ActionCompleted {
        action,
        completed: *completed,
        total: graph.len(),
        completion,
    });
}
