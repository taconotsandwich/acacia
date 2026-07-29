mod artifact;
mod collector;
mod envelope;
mod failure;
mod format;
mod manual;
mod model;
mod observation;
mod output;
mod runtime_metadata;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    time::Instant,
};

use cucumber::{
    event::{
        Cucumber as CucumberEvent, Feature as FeatureEvent, Hook, Rule as RuleEvent,
        Scenario as ScenarioEvent, Step as StepEvent,
    },
    parser, Event, World,
};

use crate::{
    fixture::fixture_step_selection, runtime_scenario_execution_id, AutomationMode, ClockControl,
    ExecutionPartition, ExecutionTarget, FixtureIdentity, PlatformTarget, RandomnessControl,
    ScenarioAdapter, ScenarioCapability, ScenarioExecutionId, ScenarioMetadata,
    ScenarioTeardownReport,
};

pub use artifact::{
    ArtifactLogicalPath, ArtifactLogicalPathError, ArtifactMediaType, ArtifactMediaTypeError,
    ScenarioArtifact, ScenarioArtifactId, ScenarioArtifactIdError, ScenarioArtifactSet,
    ScenarioArtifactSetError,
};
pub use collector::{EvidenceAggregationError, ScenarioEvidenceCollector};
pub use envelope::{AutomatedEvidenceEnvelope, AutomatedRunSubject};
pub use failure::{
    HarnessContractCode, HarnessContractCodeError, ProcessFailureOutcomeView,
    ScenarioAdapterFailurePhase, ScenarioArtifactFailureKind, ScenarioFailure,
    ScenarioFailureCategory, ScenarioFailureConstructionError, ScenarioFailureView,
    ScenarioHookErrorKind, ScenarioHookPhase, ScenarioStepErrorKind, ScenarioStepKind,
    ScenarioStepPhase,
};
pub use format::{EvidenceReport, EvidenceSummary, ScenarioEvidence, FINAL_MARKER};
pub use manual::{ManualEvidenceSubmission, ManualJudgmentArtifact};
pub use model::{
    CapabilityDecision, CapabilityDecisionEvidence, CapabilityDecisionEvidenceError,
    ScenarioTeardownEvidence, ScenarioTeardownEvidenceError, ScenarioTeardownNotStarted,
    ScenarioTeardownNotStartedKind,
};
pub use observation::{
    AuthorityBindingError, ExpectedValueAuthority, ExpectedValueAuthorityKind, ObservationContract,
    ObservationContractError, ObservationEvaluationError, ObservationExpectation, ObservationId,
    ObservationIdError, ObservationRequirement, ObservationSetContract, ObservationSetError,
    ObservationUnit, ObservationValue, ObservationValueKind, ObservationVerdict,
    ObservedObservation, TypedObservation, TypedObservationSet,
};
pub use output::{EvidenceOutput, EVIDENCE_ENV};

#[cfg(test)]
pub(crate) fn test_run_provenance(
    catalog_digest: acacia_validation::EvidenceDigest,
) -> acacia_validation::RunProvenance {
    acacia_validation::RunProvenance::new(acacia_validation::RunProvenanceInput {
        repository: acacia_validation::RepositoryState::new(
            acacia_validation::GitCommit::parse("1111111111111111111111111111111111111111")
                .unwrap(),
            false,
        ),
        catalog_digest,
        host_triple: "test-host".to_owned(),
        tool_versions: vec![
            acacia_validation::ToolVersion::new("acacia-acceptance", "test").unwrap(),
        ],
        features: Vec::new(),
        seed: None,
        fixture_digests: vec![acacia_validation::NamedDigest::new(
            "fixture-inventory",
            acacia_validation::EvidenceDigest::from_bytes(b"test fixtures"),
        )
        .unwrap()],
        log_digests: vec![acacia_validation::NamedDigest::new(
            "acceptance-report",
            acacia_validation::EvidenceDigest::from_bytes(b"test report"),
        )
        .unwrap()],
    })
    .unwrap()
}

#[derive(Clone, Debug)]
struct EvidenceSeed {
    requirement_id: acacia_validation::RequirementId,
    criticality: acacia_validation::RequirementCriticality,
    oracle_class: acacia_validation::OracleClass,
    oracle_independence: acacia_validation::OracleIndependence,
    automation: AutomationMode,
    clock: ClockControl,
    randomness: RandomnessControl,
    environment: crate::AcceptanceEnvironment,
    platform_target: Option<PlatformTarget>,
    adapters: BTreeSet<ScenarioAdapter>,
    capabilities: BTreeSet<ScenarioCapability>,
    fixture: FixtureIdentity,
}

#[derive(Debug)]
struct RunningScenario {
    seed: EvidenceSeed,
    started_at: Instant,
    fixture_steps_started: usize,
    failure_reasons: Vec<String>,
    skipped_reasons: Vec<String>,
}

#[derive(Debug)]
struct EvidenceAccumulator {
    target: ExecutionTarget,
    expected: HashMap<ScenarioExecutionId, EvidenceSeed>,
    running: HashMap<ScenarioExecutionId, RunningScenario>,
    completed: BTreeMap<ScenarioExecutionId, ScenarioEvidence>,
    pending_teardowns: BTreeMap<ScenarioExecutionId, ScenarioTeardownReport>,
    selected: usize,
    errors: Vec<String>,
    run_finished: bool,
}

impl EvidenceAccumulator {
    fn new(
        metadata: Vec<ScenarioMetadata>,
        fixtures: BTreeMap<String, FixtureIdentity>,
        partition: ExecutionPartition,
    ) -> Result<Self, String> {
        let target = partition.target();
        let metadata_ids = metadata
            .iter()
            .map(|scenario| scenario.scenario_id.to_string())
            .collect::<BTreeSet<_>>();
        let fixture_ids = fixtures.keys().cloned().collect::<BTreeSet<_>>();
        if metadata_ids != fixture_ids {
            let missing = metadata_ids
                .difference(&fixture_ids)
                .cloned()
                .collect::<Vec<_>>();
            let unexpected = fixture_ids
                .difference(&metadata_ids)
                .cloned()
                .collect::<Vec<_>>();
            return Err(format!(
                "fixture identity inventory does not exactly match scenario metadata; \
                 missing={missing:?}, unexpected={unexpected:?}"
            ));
        }
        let mut expected = HashMap::new();
        for scenario in metadata {
            if !target.matches(&scenario) {
                if scenario
                    .execution_ids()
                    .iter()
                    .any(|execution_id| partition.execution_ids().contains(execution_id))
                {
                    return Err(format!(
                        "partition selects scenario `{}` outside execution target `{target}`",
                        scenario.scenario_id
                    ));
                }
                continue;
            }
            let fixture = fixtures
                .get(scenario.scenario_id.as_str())
                .expect("fixture inventory was checked against metadata");
            for execution_id in scenario.execution_ids() {
                if !partition.execution_ids().contains(&execution_id) {
                    continue;
                }
                let seed = EvidenceSeed {
                    requirement_id: scenario.requirement_id.clone(),
                    criticality: scenario.criticality,
                    oracle_class: scenario.oracle_class,
                    oracle_independence: scenario.oracle_independence,
                    automation: scenario.automation,
                    clock: scenario.clock,
                    randomness: scenario.randomness,
                    environment: scenario.environment,
                    platform_target: scenario.platform_target,
                    adapters: scenario.adapters.clone(),
                    capabilities: scenario.capabilities.clone(),
                    fixture: fixture.clone(),
                };
                if expected.insert(execution_id.clone(), seed).is_some() {
                    return Err(format!(
                        "duplicate evidence metadata for execution identity `{execution_id}`"
                    ));
                }
            }
        }
        if expected.len() != partition.execution_ids().len() {
            let missing = partition
                .execution_ids()
                .iter()
                .filter(|execution_id| !expected.contains_key(*execution_id))
                .map(ToString::to_string)
                .collect::<Vec<_>>();
            return Err(format!(
                "execution partition references identities absent from metadata: {missing:?}"
            ));
        }
        Ok(Self {
            target,
            expected,
            running: HashMap::new(),
            completed: BTreeMap::new(),
            pending_teardowns: BTreeMap::new(),
            selected: 0,
            errors: Vec::new(),
            run_finished: false,
        })
    }

    fn start_scenario(
        &mut self,
        execution_id: ScenarioExecutionId,
        tags: &[String],
        started_at: Instant,
    ) {
        self.selected += 1;
        if self.running.contains_key(&execution_id) || self.completed.contains_key(&execution_id) {
            self.errors.push(format!(
                "duplicate scenario evidence start for execution identity `{execution_id}`"
            ));
            return;
        }
        let Some(seed) = self.expected.get(&execution_id).cloned() else {
            self.errors.push(format!(
                "selected execution identity `{execution_id}` was absent from validated metadata"
            ));
            return;
        };
        if let Err(error) = runtime_metadata::validate_runtime_tags(
            tags,
            execution_id.scenario_id().as_str(),
            &seed,
        ) {
            self.errors.push(error);
            return;
        }
        self.running.insert(
            execution_id,
            RunningScenario {
                seed,
                started_at,
                fixture_steps_started: 0,
                failure_reasons: Vec::new(),
                skipped_reasons: Vec::new(),
            },
        );
    }

    fn fail_scenario(&mut self, execution_id: &ScenarioExecutionId, reason: String) {
        let Some(running) = self.running.get_mut(execution_id) else {
            self.errors.push(format!(
                "failure event for execution identity `{execution_id}` without a start"
            ));
            return;
        };
        running.failure_reasons.push(reason);
    }

    fn skip_scenario(&mut self, execution_id: &ScenarioExecutionId, reason: String) {
        let Some(running) = self.running.get_mut(execution_id) else {
            self.errors.push(format!(
                "skipped event for execution identity `{execution_id}` without a start"
            ));
            return;
        };
        running.skipped_reasons.push(reason);
    }

    fn record_teardown(
        &mut self,
        execution_id: &ScenarioExecutionId,
        report: ScenarioTeardownReport,
    ) -> Result<(), String> {
        if !self.expected.contains_key(execution_id) {
            let error = format!(
                "teardown evidence for execution identity `{execution_id}` was absent from \
                 validated metadata"
            );
            self.errors.push(error.clone());
            return Err(error);
        }
        if self.completed.contains_key(execution_id) {
            let error = format!(
                "teardown evidence for execution identity `{execution_id}` arrived after \
                 completion"
            );
            self.errors.push(error.clone());
            return Err(error);
        }
        match self.pending_teardowns.entry(execution_id.clone()) {
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(report);
            }
            std::collections::btree_map::Entry::Occupied(_) => {
                let error = format!(
                    "teardown evidence for execution identity `{execution_id}` was recorded more \
                     than once"
                );
                self.errors.push(error.clone());
                return Err(error);
            }
        }
        Ok(())
    }

    fn finish_scenario(&mut self, execution_id: &ScenarioExecutionId, finished_at: Instant) {
        let Some(running) = self.running.remove(execution_id) else {
            self.errors.push(format!(
                "finish event for execution identity `{execution_id}` without a start"
            ));
            return;
        };
        if running.fixture_steps_started != 1 {
            self.errors.push(format!(
                "execution identity `{execution_id}` started {} fixture-selection steps; expected \
                 exactly one",
                running.fixture_steps_started
            ));
        }
        let mut failures = running.failure_reasons;
        match self.pending_teardowns.remove(execution_id) {
            Some(report) => failures.extend(report.failures().map(|failure| {
                format!(
                    "teardown {} `{}` failed: {}",
                    failure.phase, failure.resource, failure.message
                )
            })),
            None => failures.push("scenario teardown evidence was not recorded".to_owned()),
        }
        let skipped = running.skipped_reasons.join("; ");
        let failed = failures.join("; ");
        let (outcome, reason) = match (failed.is_empty(), skipped.is_empty()) {
            (false, false) => (
                acacia_validation::ValidationOutcome::Failed,
                format!("{failed}; skipped step also observed: {skipped}"),
            ),
            (false, true) => (acacia_validation::ValidationOutcome::Failed, failed),
            (true, false) => (acacia_validation::ValidationOutcome::Skipped, skipped),
            (true, true) => (
                acacia_validation::ValidationOutcome::Passed,
                "scenario completed with successful teardown".to_owned(),
            ),
        };
        let evidence = ScenarioEvidence {
            scenario_id: execution_id.scenario_id().to_string(),
            case_id: execution_id.case_id().cloned(),
            requirement_id: running.seed.requirement_id,
            criticality: running.seed.criticality,
            oracle_class: running.seed.oracle_class,
            oracle_independence: running.seed.oracle_independence,
            automation: running.seed.automation,
            clock: running.seed.clock,
            randomness: running.seed.randomness,
            environment: running.seed.environment,
            platform_target: running.seed.platform_target,
            adapters: running.seed.adapters,
            capabilities: running.seed.capabilities,
            fixture: running.seed.fixture,
            outcome,
            duration_ms: finished_at
                .saturating_duration_since(running.started_at)
                .as_millis(),
            reason,
        };
        if self
            .completed
            .insert(execution_id.clone(), evidence)
            .is_some()
        {
            self.errors.push(format!(
                "duplicate completed scenario evidence for execution identity `{execution_id}`"
            ));
        }
    }

    fn observe_fixture_step(&mut self, execution_id: &ScenarioExecutionId, step_value: &str) {
        let Some((source_kind, fixture_name)) = fixture_step_selection(step_value) else {
            return;
        };
        let Some(running) = self.running.get_mut(execution_id) else {
            self.errors.push(format!(
                "fixture-selection step for execution identity `{execution_id}` without a start"
            ));
            return;
        };
        running.fixture_steps_started += 1;
        if fixture_name != running.seed.fixture.name
            || source_kind != running.seed.fixture.source_kind
        {
            self.errors.push(format!(
                "execution identity `{execution_id}` executed {} fixture `{fixture_name}` but \
                 evidence is bound to {} fixture `{}`",
                source_kind.as_str(),
                running.seed.fixture.source_kind.as_str(),
                running.seed.fixture.name
            ));
        }
    }

    fn handle_scenario<W: World>(
        &mut self,
        scenario: &cucumber::gherkin::Scenario,
        event: &ScenarioEvent<W>,
    ) {
        let execution_id = match runtime_scenario_execution_id(scenario) {
            Ok(execution_id) => execution_id,
            Err(error) => {
                if matches!(event, ScenarioEvent::Started) {
                    self.selected += 1;
                }
                self.errors
                    .push(format!("extract runtime execution identity: {error}"));
                return;
            }
        };
        match event {
            ScenarioEvent::Started => {
                self.start_scenario(execution_id, &scenario.tags, Instant::now());
            }
            ScenarioEvent::Hook(_, Hook::Failed(_, _)) => {
                self.fail_scenario(&execution_id, "scenario hook failed".to_owned());
            }
            ScenarioEvent::Step(step, StepEvent::Started)
            | ScenarioEvent::Background(step, StepEvent::Started) => {
                self.observe_fixture_step(&execution_id, &step.value);
            }
            ScenarioEvent::Step(step, StepEvent::Skipped)
            | ScenarioEvent::Background(step, StepEvent::Skipped) => {
                self.skip_scenario(&execution_id, format!("step `{}` was skipped", step.value));
            }
            ScenarioEvent::Step(step, StepEvent::Failed(_, _, _, error))
            | ScenarioEvent::Background(step, StepEvent::Failed(_, _, _, error)) => {
                self.fail_scenario(
                    &execution_id,
                    format!("step `{}` failed: {error}", step.value),
                );
            }
            ScenarioEvent::Finished => {
                self.finish_scenario(&execution_id, Instant::now());
            }
            ScenarioEvent::Hook(_, _)
            | ScenarioEvent::Step(_, _)
            | ScenarioEvent::Background(_, _)
            | ScenarioEvent::Log(_) => {}
        }
    }

    fn handle_event<W: World>(&mut self, event: parser::Result<Event<CucumberEvent<W>>>) {
        let event = match event {
            Ok(event) => event.into_inner(),
            Err(error) => {
                self.errors.push(format!("Cucumber parser error: {error}"));
                return;
            }
        };
        match event {
            CucumberEvent::Feature(_, FeatureEvent::Scenario(scenario, retryable)) => {
                if !self.reject_retry_metadata(retryable.retries) {
                    self.handle_scenario(&scenario, &retryable.event);
                }
            }
            CucumberEvent::Feature(
                _,
                FeatureEvent::Rule(_, RuleEvent::Scenario(scenario, retryable)),
            ) => {
                if !self.reject_retry_metadata(retryable.retries) {
                    self.handle_scenario(&scenario, &retryable.event);
                }
            }
            CucumberEvent::Finished => {
                if self.run_finished {
                    self.errors
                        .push("duplicate Cucumber finished event".to_owned());
                }
                self.run_finished = true;
            }
            CucumberEvent::Started
            | CucumberEvent::ParsingFinished { .. }
            | CucumberEvent::Feature(_, _) => {}
        }
    }

    fn reject_retry_metadata(&mut self, retries: Option<cucumber::event::Retries>) -> bool {
        let Some(retries) = retries else {
            return false;
        };
        if retries.current == 0 && retries.left == 0 {
            return false;
        }
        self.errors.push(format!(
            "Cucumber retry metadata is forbidden: current={}, left={}",
            retries.current, retries.left
        ));
        true
    }

    fn finish(&self) -> Result<EvidenceReport, EvidenceAggregationError> {
        let scenarios = self.completed.values().cloned().collect::<Vec<_>>();
        let summary = EvidenceSummary {
            selected: self.selected,
            passed: scenarios
                .iter()
                .filter(|scenario| scenario.outcome == acacia_validation::ValidationOutcome::Passed)
                .count(),
            failed: scenarios
                .iter()
                .filter(|scenario| scenario.outcome == acacia_validation::ValidationOutcome::Failed)
                .count(),
            skipped: scenarios
                .iter()
                .filter(|scenario| {
                    scenario.outcome == acacia_validation::ValidationOutcome::Skipped
                })
                .count(),
        };
        let mut errors = self.errors.clone();
        if !self.run_finished {
            errors.push("Cucumber run did not emit a finished event".to_owned());
        }
        if !self.running.is_empty() {
            errors.push(format!(
                "{} selected scenario(s) never emitted a finish event",
                self.running.len()
            ));
        }
        if !self.pending_teardowns.is_empty() {
            errors.push(format!(
                "teardown evidence remained unmatched for execution identities {:?}",
                self.pending_teardowns
                    .keys()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            ));
        }
        if self.selected == 0 {
            errors.push("zero scenarios were selected".to_owned());
        }
        if self.selected != self.expected.len() {
            errors.push(format!(
                "{} execution selected {} scenario(s), but its validated partition contains {}",
                self.target,
                self.selected,
                self.expected.len()
            ));
        }
        let missing = self
            .expected
            .keys()
            .filter(|execution_id| !self.completed.contains_key(*execution_id))
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            errors.push(format!(
                "{} execution did not complete required identities {missing:?}",
                self.target
            ));
        }
        if !errors.is_empty() {
            return Err(EvidenceAggregationError {
                message: errors.join("; "),
                summary,
            });
        }
        EvidenceReport::new(self.target, scenarios)
            .map_err(|message| EvidenceAggregationError { message, summary })
    }
}

#[cfg(test)]
mod artifact_tests;
#[cfg(test)]
mod envelope_tests;
#[cfg(test)]
mod failure_tests;
#[cfg(test)]
mod manual_tests;
#[cfg(test)]
mod model_tests;
#[cfg(test)]
mod observation_relation_tests;
#[cfg(test)]
mod observation_tests;
#[cfg(test)]
mod outline_identity_tests;
#[cfg(test)]
mod retry_tests;
#[cfg(test)]
mod tests;
