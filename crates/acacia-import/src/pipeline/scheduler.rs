use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc;

use acacia_core::DependencyGraph;
use acacia_import_protocol::ImportFailure;

use super::execution::ExecutedImport;
use super::operations::PlannedImportReadiness;
use super::planning::ImportBatchPlan;
use super::{ImportOptions, ImportOutcome, ImportPipeline};

struct ExecutionCompletion {
    node: usize,
    result: Result<ExecutedImport, ImportFailure>,
}

impl ImportPipeline {
    pub(super) fn execute_import_batch(
        &mut self,
        plan: ImportBatchPlan,
    ) -> Result<Vec<ImportOutcome>, ImportFailure> {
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

        std::thread::scope(|scope| loop {
            while failures.is_empty() && active < capacity {
                let Some(Reverse(node)) = ready.pop() else {
                    break;
                };
                let planned = actions[node]
                    .take()
                    .expect("each ready import action is admitted once");
                match self.prepare_planned_import(planned, ImportOptions::default()) {
                    Ok(PlannedImportReadiness::Complete(outcome)) => {
                        mark_completed(
                            node,
                            outcome,
                            &graph,
                            &mut remaining,
                            &mut ready,
                            &mut outcomes,
                        );
                        completed += 1;
                    }
                    Ok(PlannedImportReadiness::Execute(pending)) => {
                        let importer_registry = self.importer_registry.clone();
                        let sender = sender.clone();
                        let panic_failure = pending.task_panic_failure();
                        scope.spawn(move || {
                            let result =
                                catch_unwind(AssertUnwindSafe(|| pending.run(&importer_registry)))
                                    .unwrap_or(Err(panic_failure));
                            let _ = sender.send(ExecutionCompletion { node, result });
                        });
                        active += 1;
                    }
                    Err(error) => {
                        failures.push((node, error));
                    }
                }
            }

            if completed == graph.len() || (!failures.is_empty() && active == 0) {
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
            if failures.is_empty() {
                match completion.result {
                    Ok(executed) => match self.publish_executed_import(executed) {
                        Ok(outcome) => {
                            mark_completed(
                                completion.node,
                                outcome,
                                &graph,
                                &mut remaining,
                                &mut ready,
                                &mut outcomes,
                            );
                            completed += 1;
                        }
                        Err(error) => failures.push((completion.node, error)),
                    },
                    Err(error) => failures.push((completion.node, error)),
                }
            } else if let Err(error) = completion.result {
                failures.push((completion.node, error));
            }
        });

        if !failures.is_empty() {
            return Err(failures
                .into_iter()
                .next()
                .expect("nonempty failures have a first entry")
                .1);
        }

        Ok(order
            .into_iter()
            .map(|node| {
                outcomes[node]
                    .take()
                    .expect("every scheduled import produces one outcome")
            })
            .collect())
    }
}

fn mark_completed(
    node: usize,
    outcome: ImportOutcome,
    graph: &DependencyGraph,
    remaining: &mut [usize],
    ready: &mut BinaryHeap<Reverse<usize>>,
    outcomes: &mut [Option<ImportOutcome>],
) {
    assert!(outcomes[node].replace(outcome).is_none());
    for &dependent in graph.dependents(node) {
        remaining[dependent] = remaining[dependent]
            .checked_sub(1)
            .expect("dependency graph counts each edge exactly once");
        if remaining[dependent] == 0 {
            ready.push(Reverse(dependent));
        }
    }
}
