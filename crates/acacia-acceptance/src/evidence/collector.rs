use std::{
    any::Any,
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fmt,
    num::NonZeroUsize,
    rc::Rc,
};

use cucumber::{
    cli,
    event::{
        Cucumber as CucumberEvent, Feature as FeatureEvent, Hook, HookType, Rule as RuleEvent,
        Scenario as ScenarioEvent, Step as StepEvent, StepError,
    },
    gherkin::{Step, StepType},
    parser,
    writer::Writer,
    Event, World,
};

use super::{
    accumulator::{EvidenceAccumulator, EvidenceSeed},
    AutomatedEvidenceReport, AutomatedEvidenceSummary, ScenarioFailure, ScenarioHookErrorKind,
    ScenarioHookPhase, ScenarioStepErrorKind, ScenarioStepKind, ScenarioStepPhase,
};
use crate::{
    runtime_scenario_execution_id, CapabilityExecutionPlan, ExecutionPartition, FixtureIdentity,
    ReviewedFeatureCorpus, ScenarioCompletionSink, ScenarioExecutionId, ScenarioPlan,
    ScenarioReviewStatus,
};

#[derive(Clone, Debug)]
pub struct ScenarioEvidenceCollector {
    state: Rc<RefCell<EvidenceAccumulator>>,
    plans: Rc<RefCell<BTreeMap<ScenarioExecutionId, ScenarioPlan>>>,
    runnable_ids: Rc<BTreeSet<ScenarioExecutionId>>,
}

impl ScenarioEvidenceCollector {
    pub fn new(
        reviewed: &ReviewedFeatureCorpus,
        fixtures: BTreeMap<String, FixtureIdentity>,
        partition: ExecutionPartition,
        capability_plan: CapabilityExecutionPlan,
    ) -> Result<Self, String> {
        let target = partition.target();
        validate_fixture_inventory(reviewed, &fixtures)?;
        let mut seeds = Vec::new();
        let mut approved_ids = BTreeSet::new();
        for metadata in reviewed
            .metadata()
            .iter()
            .filter(|metadata| target.matches(metadata))
        {
            let fixture = fixtures
                .get(metadata.scenario_id.as_str())
                .expect("reviewed fixture inventory was validated")
                .clone();
            for execution_id in metadata.execution_ids() {
                let authority = reviewed.evidence_authority(&execution_id)?;
                if authority.review_status() == ScenarioReviewStatus::Approved {
                    approved_ids.insert(execution_id);
                }
                seeds.push(EvidenceSeed {
                    authority,
                    fixture: fixture.clone(),
                });
            }
        }
        if partition.execution_ids() != &approved_ids {
            return Err(execution_inventory_mismatch(
                "approved execution partition",
                &approved_ids,
                partition.execution_ids(),
            ));
        }

        Self::from_accumulator(EvidenceAccumulator::new(
            target,
            reviewed.catalog_digest().clone(),
            seeds,
            capability_plan,
        )?)
    }

    #[cfg(test)]
    pub(super) fn for_test(accumulator: EvidenceAccumulator) -> Result<Self, String> {
        Self::from_accumulator(accumulator)
    }

    fn from_accumulator(accumulator: EvidenceAccumulator) -> Result<Self, String> {
        let state = Rc::new(RefCell::new(accumulator));
        let plan_inputs = state.borrow().runnable_plans();
        let runnable_ids = plan_inputs
            .iter()
            .map(|(execution_id, _, _, _)| execution_id.clone())
            .collect::<BTreeSet<_>>();
        let mut plans = BTreeMap::new();
        for (execution_id, metadata, fixture, decision) in plan_inputs {
            let sink_state = Rc::clone(&state);
            let completion_sink =
                ScenarioCompletionSink::from_recorder(move |execution_id, draft, report| {
                    sink_state
                        .borrow_mut()
                        .record_completion(execution_id, draft, report)
                });
            let plan = ScenarioPlan::new(
                execution_id.clone(),
                metadata,
                fixture,
                decision,
                completion_sink,
            )?;
            if plans.insert(execution_id.clone(), plan).is_some() {
                return Err(format!(
                    "duplicate scenario plan for execution identity `{execution_id}`"
                ));
            }
        }
        Ok(Self {
            state,
            plans: Rc::new(RefCell::new(plans)),
            runnable_ids: Rc::new(runnable_ids),
        })
    }

    #[must_use]
    pub fn writer(&self) -> ScenarioEvidenceWriter {
        ScenarioEvidenceWriter {
            state: Rc::clone(&self.state),
        }
    }

    pub fn take_scenario_plan(
        &self,
        execution_id: &ScenarioExecutionId,
    ) -> Result<ScenarioPlan, String> {
        if let Some(plan) = self.plans.borrow_mut().remove(execution_id) {
            return Ok(plan);
        }
        if self.runnable_ids.contains(execution_id) {
            Err(format!(
                "scenario plan for execution identity `{execution_id}` was already consumed"
            ))
        } else {
            Err(format!(
                "execution identity `{execution_id}` is not an available approved scenario"
            ))
        }
    }

    pub fn finish(&self) -> Result<AutomatedEvidenceReport, EvidenceAggregationError> {
        let result = self.state.borrow_mut().finish();
        self.plans.borrow_mut().clear();
        result
    }
}

#[derive(Clone, Debug)]
pub struct ScenarioEvidenceWriter {
    state: Rc<RefCell<EvidenceAccumulator>>,
}

impl<W: World> Writer<W> for ScenarioEvidenceWriter {
    type Cli = cli::Empty;

    async fn handle_event(
        &mut self,
        event: parser::Result<Event<CucumberEvent<W>>>,
        _: &Self::Cli,
    ) {
        handle_event(&mut self.state.borrow_mut(), event);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceAggregationError {
    message: String,
    summary: AutomatedEvidenceSummary,
}

impl EvidenceAggregationError {
    pub(super) fn new(message: impl Into<String>, summary: AutomatedEvidenceSummary) -> Self {
        Self {
            message: message.into(),
            summary,
        }
    }

    #[must_use]
    pub fn marker(&self) -> String {
        format!(
            "ACACIA_ACCEPTANCE_FINAL_V1 selected={} passed={} failed={} unavailable={} skipped={} \
             disputed={}",
            self.summary.selected(),
            self.summary.passed(),
            self.summary.failed(),
            self.summary.unavailable(),
            self.summary.skipped(),
            self.summary.disputed()
        )
    }
}

impl fmt::Display for EvidenceAggregationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for EvidenceAggregationError {}

fn handle_event<W: World>(
    state: &mut EvidenceAccumulator,
    event: parser::Result<Event<CucumberEvent<W>>>,
) {
    let event = match event {
        Ok(event) => event.into_inner(),
        Err(error) => {
            state.record_error(
                "cucumber.parser.invalid",
                format!("Cucumber parser error: {error}"),
            );
            return;
        }
    };
    match event {
        CucumberEvent::Feature(_, FeatureEvent::Scenario(scenario, retryable)) => {
            if !reject_retry_metadata(state, retryable.retries) {
                handle_scenario(state, &scenario, &retryable.event);
            }
        }
        CucumberEvent::Feature(
            _,
            FeatureEvent::Rule(_, RuleEvent::Scenario(scenario, retryable)),
        ) => {
            if !reject_retry_metadata(state, retryable.retries) {
                handle_scenario(state, &scenario, &retryable.event);
            }
        }
        CucumberEvent::Finished => state.mark_run_finished(),
        CucumberEvent::Started
        | CucumberEvent::ParsingFinished { .. }
        | CucumberEvent::Feature(_, _) => {}
    }
}

fn handle_scenario<W: World>(
    state: &mut EvidenceAccumulator,
    scenario: &cucumber::gherkin::Scenario,
    event: &ScenarioEvent<W>,
) {
    let execution_id = match runtime_scenario_execution_id(scenario) {
        Ok(execution_id) => execution_id,
        Err(error) => {
            state.record_error(
                "cucumber.execution-id.invalid",
                format!("extract runtime execution identity: {error}"),
            );
            return;
        }
    };
    match event {
        ScenarioEvent::Started => state.start_scenario(execution_id, &scenario.tags),
        ScenarioEvent::Hook(hook_type, Hook::Failed(_, info)) => {
            match hook_failure(*hook_type, info) {
                Ok(failure) => state.record_event_failure(&execution_id, failure),
                Err(error) => state.record_error("cucumber.hook-failure.invalid", error),
            }
        }
        ScenarioEvent::Step(step, StepEvent::Started)
        | ScenarioEvent::Background(step, StepEvent::Started) => {
            state.observe_fixture_step(&execution_id, &step.value);
        }
        ScenarioEvent::Step(step, StepEvent::Skipped) => record_step_failure(
            state,
            &execution_id,
            step,
            ScenarioStepPhase::Scenario,
            ScenarioStepErrorKind::MissingDefinition,
            "step has no matching definition",
        ),
        ScenarioEvent::Background(step, StepEvent::Skipped) => record_step_failure(
            state,
            &execution_id,
            step,
            ScenarioStepPhase::Background,
            ScenarioStepErrorKind::MissingDefinition,
            "step has no matching definition",
        ),
        ScenarioEvent::Step(step, StepEvent::Failed(_, _, _, error)) => {
            record_cucumber_step_failure(
                state,
                &execution_id,
                step,
                ScenarioStepPhase::Scenario,
                error,
            );
        }
        ScenarioEvent::Background(step, StepEvent::Failed(_, _, _, error)) => {
            record_cucumber_step_failure(
                state,
                &execution_id,
                step,
                ScenarioStepPhase::Background,
                error,
            );
        }
        ScenarioEvent::Finished => state.finish_scenario(&execution_id),
        ScenarioEvent::Hook(_, _)
        | ScenarioEvent::Step(_, _)
        | ScenarioEvent::Background(_, _)
        | ScenarioEvent::Log(_) => {}
    }
}

fn record_cucumber_step_failure(
    state: &mut EvidenceAccumulator,
    execution_id: &ScenarioExecutionId,
    step: &Step,
    phase: ScenarioStepPhase,
    error: &StepError,
) {
    let kind = match error {
        StepError::NotFound => ScenarioStepErrorKind::MissingDefinition,
        StepError::AmbiguousMatch(_) => ScenarioStepErrorKind::AmbiguousDefinition,
        StepError::Panic(_) => ScenarioStepErrorKind::Panic,
    };
    record_step_failure(state, execution_id, step, phase, kind, error.to_string());
}

fn record_step_failure(
    state: &mut EvidenceAccumulator,
    execution_id: &ScenarioExecutionId,
    step: &Step,
    phase: ScenarioStepPhase,
    error_kind: ScenarioStepErrorKind,
    diagnostic: impl Into<String>,
) {
    let Some(source_line) = NonZeroUsize::new(step.position.line) else {
        state.record_error(
            "cucumber.step-line.invalid",
            format!(
                "step `{}` for execution identity `{execution_id}` has source line zero",
                step.value
            ),
        );
        return;
    };
    match ScenarioFailure::step(
        phase,
        step_kind(step.ty),
        source_line,
        step.value.clone(),
        error_kind,
        diagnostic,
    ) {
        Ok(failure) => state.record_event_failure(execution_id, failure),
        Err(error) => state.record_error(
            "cucumber.step-failure.invalid",
            format!("construct step failure for execution identity `{execution_id}`: {error}"),
        ),
    }
}

fn hook_failure(
    hook_type: HookType,
    info: &cucumber::event::Info,
) -> Result<ScenarioFailure, String> {
    let phase = match hook_type {
        HookType::Before => ScenarioHookPhase::Before,
        HookType::After => ScenarioHookPhase::After,
    };
    ScenarioFailure::hook(phase, ScenarioHookErrorKind::Panic, panic_diagnostic(info))
        .map_err(|error| format!("construct hook failure: {error}"))
}

fn panic_diagnostic(info: &cucumber::event::Info) -> String {
    let payload: &dyn Any = info.as_ref();
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| {
            payload
                .downcast_ref::<&str>()
                .map(|value| (*value).to_owned())
        })
        .unwrap_or_else(|| "hook panicked with a non-string payload".to_owned())
}

const fn step_kind(kind: StepType) -> ScenarioStepKind {
    match kind {
        StepType::Given => ScenarioStepKind::Given,
        StepType::When => ScenarioStepKind::When,
        StepType::Then => ScenarioStepKind::Then,
    }
}

pub(super) fn reject_retry_metadata(
    state: &mut EvidenceAccumulator,
    retries: Option<cucumber::event::Retries>,
) -> bool {
    let Some(retries) = retries else {
        return false;
    };
    if retries.current == 0 && retries.left == 0 {
        return false;
    }
    state.record_error(
        "cucumber.retry.forbidden",
        format!(
            "Cucumber retry metadata is forbidden: current={}, left={}",
            retries.current, retries.left
        ),
    );
    true
}

fn validate_fixture_inventory(
    reviewed: &ReviewedFeatureCorpus,
    fixtures: &BTreeMap<String, FixtureIdentity>,
) -> Result<(), String> {
    let metadata_ids = reviewed
        .metadata()
        .iter()
        .map(|scenario| scenario.scenario_id.to_string())
        .collect::<BTreeSet<_>>();
    let fixture_ids = fixtures.keys().cloned().collect::<BTreeSet<_>>();
    if metadata_ids == fixture_ids {
        return Ok(());
    }
    let missing = metadata_ids
        .difference(&fixture_ids)
        .cloned()
        .collect::<Vec<_>>();
    let unexpected = fixture_ids
        .difference(&metadata_ids)
        .cloned()
        .collect::<Vec<_>>();
    Err(format!(
        "fixture identity inventory does not exactly match reviewed scenarios; \
         missing={missing:?}, unexpected={unexpected:?}"
    ))
}

fn execution_inventory_mismatch(
    label: &str,
    expected: &BTreeSet<ScenarioExecutionId>,
    actual: &BTreeSet<ScenarioExecutionId>,
) -> String {
    let missing = expected
        .difference(actual)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let unexpected = actual
        .difference(expected)
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    format!(
        "{label} does not match reviewed authority; missing={missing:?}, unexpected={unexpected:?}"
    )
}

#[cfg(test)]
mod tests {
    use cucumber::{
        event::{Scenario as ScenarioEvent, Source, Step as StepEvent},
        gherkin::{LineCol, Scenario, Span, Step, StepType},
    };

    use super::handle_scenario;
    use crate::{
        evidence::tests::{accumulator, completion, metadata, tags_for},
        AcceptanceWorld, CapabilityExecutionDecision, ScenarioFailureView, ScenarioStepErrorKind,
        ScenarioStepPhase, ScenarioTeardownReport,
    };

    #[test]
    fn cucumber_skipped_step_is_a_missing_definition_failure_not_a_skip() {
        let metadata = metadata("runtime-skipped-definition-001");
        let execution_id = metadata.execution_ids().into_iter().next().unwrap();
        let step = Step {
            keyword: "Then ".to_owned(),
            ty: StepType::Then,
            value: "a required definition exists".to_owned(),
            docstring: None,
            table: None,
            span: Span::default(),
            position: LineCol { line: 9, col: 1 },
        };
        let scenario = Scenario {
            keyword: "Scenario".to_owned(),
            name: metadata.scenario.clone(),
            description: None,
            steps: vec![step.clone()],
            examples: Vec::new(),
            tags: tags_for(&metadata),
            span: Span::default(),
            position: LineCol { line: 4, col: 1 },
        };
        let mut accumulator = accumulator(metadata.clone());
        handle_scenario::<AcceptanceWorld>(&mut accumulator, &scenario, &ScenarioEvent::Started);
        handle_scenario::<AcceptanceWorld>(
            &mut accumulator,
            &scenario,
            &ScenarioEvent::<AcceptanceWorld>::Step(Source::new(step), StepEvent::Skipped),
        );
        accumulator
            .observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
        accumulator
            .record_completion(
                &execution_id,
                completion(
                    &metadata,
                    CapabilityExecutionDecision::for_test(execution_id.clone(), Vec::new()),
                ),
                ScenarioTeardownReport::successful_for_test(),
            )
            .unwrap();
        handle_scenario::<AcceptanceWorld>(&mut accumulator, &scenario, &ScenarioEvent::Finished);
        accumulator.mark_run_finished();

        let report = accumulator.finish().unwrap();
        let outcome = report.scenarios()[0].outcome_record();
        assert!(outcome.skips().is_empty());
        assert!(outcome.failures().iter().any(|failure| matches!(
            failure.view(),
            ScenarioFailureView::Step {
                phase: ScenarioStepPhase::Scenario,
                error_kind: ScenarioStepErrorKind::MissingDefinition,
                ..
            }
        )));
    }
}
