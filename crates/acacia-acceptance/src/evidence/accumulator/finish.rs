use std::collections::BTreeSet;

use crate::ScenarioExecutionId;

use super::super::{
    AutomatedEvidenceReport, ScenarioFailure, ScenarioOutcomeEvidence, ScenarioSkip,
    collector::EvidenceAggregationError, outcome::CompletedScenarioEvidence,
};
use super::{EvidenceAccumulator, lifecycle, state::ScenarioCompletion};

impl EvidenceAccumulator {
    pub(in crate::evidence) fn finish(
        &mut self,
    ) -> Result<AutomatedEvidenceReport, EvidenceAggregationError> {
        if self.sealed {
            return Err(EvidenceAggregationError::new(
                "scenario evidence collector was finished more than once",
            ));
        }
        self.sealed = true;
        if !self.run_finished {
            self.record_internal_error(
                "cucumber.finished.missing",
                "Cucumber run did not emit a finished event",
            );
        }
        self.terminalize_unfinished();
        let completed_ids = self.completed.keys().cloned().collect::<BTreeSet<_>>();
        if completed_ids != self.inventory_ids {
            self.record_internal_error(
                "scenario.inventory.incomplete",
                lifecycle::inventory_mismatch(
                    "completed scenario evidence",
                    &self.inventory_ids,
                    &completed_ids,
                ),
            );
        }
        let records = std::mem::take(&mut self.completed)
            .into_values()
            .collect::<Vec<_>>();
        AutomatedEvidenceReport::new(
            self.target,
            self.catalog_digest.clone(),
            self.inventory_ids.clone(),
            records,
            std::mem::take(&mut self.run_failures),
        )
        .map_err(EvidenceAggregationError::new)
    }

    fn terminalize_unfinished(&mut self) {
        let missing = self
            .runnable
            .keys()
            .filter(|execution_id| !self.completed.contains_key(*execution_id))
            .cloned()
            .collect::<Vec<_>>();
        for execution_id in missing {
            let running = self.running.remove(&execution_id);
            let was_running = running.is_some();
            let (mut failures, skips, fixture_steps_started) = running
                .map(|running| {
                    (
                        running.failures,
                        running.skips,
                        Some(running.fixture_steps_started),
                    )
                })
                .unwrap_or_default();
            let fixture_selection_step_expected = self
                .runnable
                .get(&execution_id)
                .expect("an unfinished scenario must retain its reviewed seed")
                .fixture_selection_step_expected;
            if let Some(failure) = fixture_steps_started.and_then(|count| {
                lifecycle::fixture_selection_failure(count, fixture_selection_step_expected)
            }) {
                failures.push(failure);
            }
            let completion = self.completions.remove(&execution_id);
            let had_completion = completion.is_some();
            let diagnostic = match (was_running, had_completion) {
                (true, true) => {
                    "scenario handed off completion but never emitted a finished event".to_owned()
                }
                (true, false) => {
                    "scenario started but never handed off completion or emitted a finished event"
                        .to_owned()
                }
                (false, true) => {
                    "scenario handed off completion without a matching event lifecycle".to_owned()
                }
                (false, false) => {
                    "runnable reviewed scenario was never selected for execution".to_owned()
                }
            };
            let failure = lifecycle::harness_failure("scenario.execution.incomplete", diagnostic)
                .expect("fixed harness failure is valid");
            failures.push(failure);
            if let Some(completion) = completion {
                self.record_unfinished_completion(&execution_id, completion, failures, skips);
            } else {
                self.record_missing_completion(&execution_id, failures);
            }
        }
        self.running.clear();
        self.completions.clear();
    }

    fn record_unfinished_completion(
        &mut self,
        execution_id: &ScenarioExecutionId,
        completion: ScenarioCompletion,
        failures: Vec<ScenarioFailure>,
        skips: Vec<ScenarioSkip>,
    ) {
        let expected = self
            .runnable
            .get(execution_id)
            .expect("a handed-off completion must retain its reviewed seed")
            .clone();
        let completed = CompletedScenarioEvidence::from_completion(
            completion.draft,
            failures,
            skips,
            completion.teardown,
        );
        match ScenarioOutcomeEvidence::completed(&expected.authority, completed) {
            Ok(outcome) => {
                if let Err(error) =
                    self.insert_record(expected.authority, expected.fixture, outcome)
                {
                    self.record_internal_error("scenario.record.invalid", error);
                }
            }
            Err(error) => self.record_invalid_completion(
                execution_id,
                format!("unfinished scenario completion evidence was invalid: {error}"),
            ),
        }
    }
}
