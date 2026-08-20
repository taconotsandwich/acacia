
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
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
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
