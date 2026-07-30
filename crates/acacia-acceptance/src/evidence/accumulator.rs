use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::EvidenceDigest;

use crate::{
    contract::ScenarioEvidenceAuthority, fixture::fixture_step_selection,
    CapabilityExecutionDecision, CapabilityExecutionPlan, CapabilityPreflightStatus,
    ExecutionTarget, FixtureIdentity, ScenarioExecutionId, ScenarioReviewStatus,
    ScenarioTeardownReport,
};

use super::{
    collector::EvidenceAggregationError, outcome::CompletedScenarioEvidence, runtime_metadata,
    AutomatedEvidenceReport, AutomatedRunFailure, AutomatedScenarioEvidenceRecord, ScenarioFailure,
    ScenarioOutcomeEvidence, ScenarioSkip,
};
use crate::scenario::ScenarioCompletionDraft;

mod lifecycle;

#[derive(Clone, Debug)]
pub(super) struct EvidenceSeed {
    pub(super) authority: ScenarioEvidenceAuthority,
    pub(super) fixture: Option<FixtureIdentity>,
    pub(super) fixture_selection_step_expected: bool,
}

#[derive(Clone, Debug)]
struct RunnableScenario {
    authority: ScenarioEvidenceAuthority,
    fixture: Option<FixtureIdentity>,
    fixture_selection_step_expected: bool,
    capability_decision: CapabilityExecutionDecision,
}

#[derive(Debug, Default)]
struct RunningScenario {
    fixture_steps_started: usize,
    failures: Vec<ScenarioFailure>,
    skips: Vec<ScenarioSkip>,
}

#[derive(Debug)]
struct ScenarioCompletion {
    draft: ScenarioCompletionDraft,
    teardown: ScenarioTeardownReport,
}

#[derive(Debug)]
pub(super) struct EvidenceAccumulator {
    target: ExecutionTarget,
    catalog_digest: EvidenceDigest,
    inventory_ids: BTreeSet<ScenarioExecutionId>,
    runnable: BTreeMap<ScenarioExecutionId, RunnableScenario>,
    running: BTreeMap<ScenarioExecutionId, RunningScenario>,
    completions: BTreeMap<ScenarioExecutionId, ScenarioCompletion>,
    completed: BTreeMap<ScenarioExecutionId, AutomatedScenarioEvidenceRecord>,
    run_failures: Vec<AutomatedRunFailure>,
    run_finished: bool,
    sealed: bool,
}

impl EvidenceAccumulator {
    pub(super) fn new(
        target: ExecutionTarget,
        catalog_digest: EvidenceDigest,
        seeds: Vec<EvidenceSeed>,
        capability_plan: CapabilityExecutionPlan,
    ) -> Result<Self, String> {
        let decisions = capability_plan
            .decisions()
            .map(|decision| (decision.execution_id().clone(), decision.clone()))
            .collect();
        Self::from_decisions(target, catalog_digest, seeds, decisions)
    }

    #[cfg(test)]
    pub(super) fn for_test(
        target: ExecutionTarget,
        seeds: Vec<EvidenceSeed>,
        decisions: Vec<CapabilityExecutionDecision>,
    ) -> Result<Self, String> {
        let decisions = decisions
            .into_iter()
            .map(|decision| (decision.execution_id().clone(), decision))
            .collect();
        Self::from_decisions(
            target,
            EvidenceDigest::from_bytes(b"collector test catalog"),
            seeds,
            decisions,
        )
    }

    fn from_decisions(
        target: ExecutionTarget,
        catalog_digest: EvidenceDigest,
        seeds: Vec<EvidenceSeed>,
        decisions: BTreeMap<ScenarioExecutionId, CapabilityExecutionDecision>,
    ) -> Result<Self, String> {
        if !target.is_automated() {
            return Err("scenario evidence collector requires an automated target".to_owned());
        }
        if seeds.is_empty() {
            return Err(format!(
                "{target} has no reviewed scenario evidence authorities"
            ));
        }
        let decision_ids = decisions.keys().cloned().collect::<BTreeSet<_>>();
        let approved_ids = seeds
            .iter()
            .filter(|seed| seed.authority.review_status() == ScenarioReviewStatus::Approved)
            .map(|seed| seed.authority.execution_id().clone())
            .collect::<BTreeSet<_>>();
        if decision_ids != approved_ids {
            return Err(lifecycle::inventory_mismatch(
                "capability execution plan",
                &approved_ids,
                &decision_ids,
            ));
        }

        let mut accumulator = Self {
            target,
            catalog_digest,
            inventory_ids: BTreeSet::new(),
            runnable: BTreeMap::new(),
            running: BTreeMap::new(),
            completions: BTreeMap::new(),
            completed: BTreeMap::new(),
            run_failures: Vec::new(),
            run_finished: false,
            sealed: false,
        };
        for seed in seeds {
            accumulator.install_seed(seed, &decisions)?;
        }
        Ok(accumulator)
    }

    fn install_seed(
        &mut self,
        seed: EvidenceSeed,
        decisions: &BTreeMap<ScenarioExecutionId, CapabilityExecutionDecision>,
    ) -> Result<(), String> {
        let execution_id = seed.authority.execution_id().clone();
        if !self.target.matches(seed.authority.metadata()) {
            return Err(format!(
                "execution identity `{execution_id}` is outside collector target `{}`",
                self.target
            ));
        }
        if !self.inventory_ids.insert(execution_id.clone()) {
            return Err(format!(
                "duplicate scenario evidence authority for execution identity `{execution_id}`"
            ));
        }
        if seed.fixture_selection_step_expected && seed.fixture.is_none() {
            return Err(format!(
                "execution identity `{execution_id}` declares a fixture-selection step without a \
                 reviewed fixture identity"
            ));
        }
        match seed.authority.review_status() {
            ScenarioReviewStatus::Disputed => {
                let outcome = ScenarioOutcomeEvidence::disputed(&seed.authority)
                    .map_err(|error| error.to_string())?;
                self.insert_record(seed.authority, seed.fixture, outcome)?;
            }
            ScenarioReviewStatus::Approved => {
                let decision = decisions.get(&execution_id).ok_or_else(|| {
                    format!(
                        "approved execution identity `{execution_id}` has no capability decision"
                    )
                })?;
                match decision.status() {
                    CapabilityPreflightStatus::Available => {
                        self.runnable.insert(
                            execution_id,
                            RunnableScenario {
                                authority: seed.authority,
                                fixture: seed.fixture,
                                fixture_selection_step_expected: seed
                                    .fixture_selection_step_expected,
                                capability_decision: decision.clone(),
                            },
                        );
                    }
                    CapabilityPreflightStatus::Unavailable => {
                        let outcome = ScenarioOutcomeEvidence::capability_unavailable(
                            &seed.authority,
                            decision,
                        )
                        .map_err(|error| error.to_string())?;
                        self.insert_record(seed.authority, seed.fixture, outcome)?;
                    }
                    CapabilityPreflightStatus::Failed => {
                        let outcome =
                            ScenarioOutcomeEvidence::capability_failed(&seed.authority, decision)
                                .map_err(|error| error.to_string())?;
                        self.insert_record(seed.authority, seed.fixture, outcome)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn runnable_plans(
        &self,
    ) -> Vec<(
        ScenarioEvidenceAuthority,
        Option<FixtureIdentity>,
        CapabilityExecutionDecision,
    )> {
        self.runnable
            .values()
            .map(|scenario| {
                (
                    scenario.authority.clone(),
                    scenario.fixture.clone(),
                    scenario.capability_decision.clone(),
                )
            })
            .collect()
    }

    pub(super) fn record_completion(
        &mut self,
        execution_id: &ScenarioExecutionId,
        draft: ScenarioCompletionDraft,
        teardown: ScenarioTeardownReport,
    ) -> Result<(), String> {
        if self.sealed {
            return Err(
                "scenario completion cannot mutate a sealed evidence accumulator".to_owned(),
            );
        }
        let result = self
            .validate_completion(execution_id, &draft)
            .and_then(|()| {
                if self.completions.contains_key(execution_id) {
                    return Err(format!(
                    "scenario completion for execution identity `{execution_id}` was recorded more \
                     than once"
                ));
                }
                self.completions
                    .insert(execution_id.clone(), ScenarioCompletion { draft, teardown });
                Ok(())
            });
        if let Err(error) = &result {
            self.record_internal_error("scenario.completion.invalid", error.clone());
        }
        result
    }

    fn validate_completion(
        &self,
        execution_id: &ScenarioExecutionId,
        draft: &ScenarioCompletionDraft,
    ) -> Result<(), String> {
        let expected = self.runnable.get(execution_id).ok_or_else(|| {
            format!("scenario completion for execution identity `{execution_id}` is not runnable")
        })?;
        if !self.running.contains_key(execution_id) {
            return Err(format!(
                "scenario completion for execution identity `{execution_id}` arrived without a \
                 start event"
            ));
        }
        if draft.capability_decision != expected.capability_decision {
            return Err(format!(
                "scenario completion for execution identity `{execution_id}` changed its exact \
                 capability decision"
            ));
        }
        Ok(())
    }

    pub(super) fn start_scenario(&mut self, execution_id: ScenarioExecutionId, tags: &[String]) {
        if self.sealed {
            return;
        }
        if self.running.contains_key(&execution_id)
            || self.completions.contains_key(&execution_id)
            || self.completed.contains_key(&execution_id)
        {
            self.record_internal_error(
                "scenario.start.duplicate",
                format!(
                    "duplicate scenario evidence start for execution identity `{execution_id}`"
                ),
            );
            return;
        }
        let Some(expected) = self.runnable.get(&execution_id) else {
            self.record_internal_error(
                "scenario.start.outside-partition",
                format!(
                    "selected execution identity `{execution_id}` is not in the runnable reviewed \
                     partition"
                ),
            );
            return;
        };
        let tag_error = runtime_metadata::validate_runtime_tags(
            tags,
            execution_id.scenario_id().as_str(),
            expected.authority.metadata(),
        )
        .err();
        self.running
            .insert(execution_id.clone(), RunningScenario::default());
        if let Some(error) = tag_error {
            let failure = lifecycle::harness_failure("runtime.tags.invalid", error)
                .expect("fixed runtime-tag failure is valid");
            self.record_event_failure(&execution_id, failure);
        }
    }

    pub(super) fn record_event_failure(
        &mut self,
        execution_id: &ScenarioExecutionId,
        failure: ScenarioFailure,
    ) {
        if self.sealed {
            return;
        }
        let Some(running) = self.running.get_mut(execution_id) else {
            self.record_internal_error(
                "scenario.failure.without-start",
                format!("failure event for execution identity `{execution_id}` without a start"),
            );
            return;
        };
        if !running.failures.contains(&failure) {
            running.failures.push(failure);
        }
    }

    pub(super) fn observe_fixture_step(
        &mut self,
        execution_id: &ScenarioExecutionId,
        step_value: &str,
    ) {
        if self.sealed {
            return;
        }
        let Some((source_kind, fixture_name)) = fixture_step_selection(step_value) else {
            return;
        };
        let Some(running) = self.running.get_mut(execution_id) else {
            self.record_internal_error(
                "scenario.fixture.without-start",
                format!(
                    "fixture-selection step for execution identity `{execution_id}` without a start"
                ),
            );
            return;
        };
        running.fixture_steps_started += 1;
        let expected = self
            .runnable
            .get(execution_id)
            .expect("a running scenario must retain its reviewed seed")
            .fixture
            .as_ref();
        if let Some(expected) = expected {
            if fixture_name != expected.name || source_kind != expected.source_kind {
                match ScenarioFailure::fixture_binding(
                    expected.clone(),
                    source_kind,
                    fixture_name,
                    None,
                ) {
                    Ok(failure) => running.failures.push(failure),
                    Err(error) => self.record_internal_error(
                        "scenario.fixture.failure-invalid",
                        format!("construct fixture-binding failure for `{execution_id}`: {error}"),
                    ),
                }
            }
        }
    }

    pub(super) fn finish_scenario(&mut self, execution_id: &ScenarioExecutionId) {
        if self.sealed {
            return;
        }
        let Some(mut running) = self.running.remove(execution_id) else {
            self.record_internal_error(
                "scenario.finish.without-start",
                format!("finish event for execution identity `{execution_id}` without a start"),
            );
            return;
        };
        let fixture_selection_step_expected = self
            .runnable
            .get(execution_id)
            .expect("a running scenario must retain its reviewed seed")
            .fixture_selection_step_expected;
        if let Some(failure) = lifecycle::fixture_selection_failure(
            running.fixture_steps_started,
            fixture_selection_step_expected,
        ) {
            running.failures.push(failure);
        }
        let Some(completion) = self.completions.remove(execution_id) else {
            running.failures.push(
                lifecycle::harness_failure(
                    "scenario.completion.missing",
                    "scenario finished without the one-shot completion handoff",
                )
                .expect("fixed harness failure is valid"),
            );
            self.record_missing_completion(execution_id, running.failures);
            return;
        };
        let expected = self
            .runnable
            .get(execution_id)
            .expect("a completed runnable scenario must retain its reviewed seed")
            .clone();
        let completed = CompletedScenarioEvidence::from_completion(
            completion.draft,
            running.failures,
            running.skips,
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
                format!("completed scenario evidence was invalid: {error}"),
            ),
        }
    }

    fn record_missing_completion(
        &mut self,
        execution_id: &ScenarioExecutionId,
        failures: Vec<ScenarioFailure>,
    ) {
        let Some(expected) = self.runnable.get(execution_id).cloned() else {
            self.record_internal_error(
                "scenario.terminal.unknown",
                format!("cannot finalize missing completion for unknown identity `{execution_id}`"),
            );
            return;
        };
        match ScenarioOutcomeEvidence::harness_failed(
            &expected.authority,
            &expected.capability_decision,
            failures,
        ) {
            Ok(outcome) => {
                if let Err(error) =
                    self.insert_record(expected.authority, expected.fixture, outcome)
                {
                    self.record_internal_error("scenario.record.invalid", error);
                }
            }
            Err(error) => self.record_internal_error(
                "scenario.terminal.invalid",
                format!("derive missing-completion terminal for `{execution_id}`: {error}"),
            ),
        }
    }

    fn record_invalid_completion(
        &mut self,
        execution_id: &ScenarioExecutionId,
        diagnostic: String,
    ) {
        let failure = lifecycle::harness_failure("scenario.evidence.invalid", diagnostic)
            .expect("fixed harness failure is valid");
        self.record_missing_completion(execution_id, vec![failure]);
    }

    fn insert_record(
        &mut self,
        authority: ScenarioEvidenceAuthority,
        fixture: Option<FixtureIdentity>,
        outcome: ScenarioOutcomeEvidence,
    ) -> Result<(), String> {
        let execution_id = authority.execution_id().clone();
        let record = AutomatedScenarioEvidenceRecord::from_runtime(&authority, fixture, outcome)?;
        if self
            .completed
            .insert(execution_id.clone(), record)
            .is_some()
        {
            return Err(format!(
                "duplicate completed scenario evidence for execution identity `{execution_id}`"
            ));
        }
        Ok(())
    }

    fn record_internal_error(&mut self, code: &str, diagnostic: impl Into<String>) {
        lifecycle::record_run_failure(&mut self.run_failures, code, diagnostic);
    }

    pub(super) fn record_error(&mut self, code: &str, diagnostic: impl Into<String>) {
        if !self.sealed {
            self.record_internal_error(code, diagnostic);
        }
    }

    pub(super) fn mark_run_finished(&mut self) {
        if self.sealed {
            return;
        }
        if self.run_finished {
            self.record_internal_error(
                "cucumber.finished.duplicate",
                "duplicate Cucumber finished event",
            );
        }
        self.run_finished = true;
    }

    pub(super) fn finish(&mut self) -> Result<AutomatedEvidenceReport, EvidenceAggregationError> {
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
