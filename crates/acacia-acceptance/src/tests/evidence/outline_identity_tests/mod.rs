use super::tests::{accumulator_for_metadata, completion, metadata, tags_for};
use crate::{
    CapabilityExecutionDecision, GherkinScenarioId, ScenarioCaseId, ScenarioCaseMetadata,
    ScenarioEvidenceCollector, ScenarioExecutionId, ScenarioMetadata, ScenarioOutcome,
    ScenarioTeardownReport,
};

fn outline_metadata(scenario_id: &str) -> ScenarioMetadata {
    let mut metadata = metadata(scenario_id);
    metadata.cases = ["first-case", "second-case"]
        .into_iter()
        .enumerate()
        .map(|(index, case_id)| {
            ScenarioCaseMetadata::reviewed(ScenarioCaseId::parse(case_id).unwrap(), 1 + index)
                .unwrap()
        })
        .collect();
    metadata
}

fn row(scenario_id: &str, case_id: &str) -> ScenarioExecutionId {
    ScenarioExecutionId::outline(
        GherkinScenarioId::parse(scenario_id).unwrap(),
        ScenarioCaseId::parse(case_id).unwrap(),
    )
}

fn complete_row(
    accumulator: &mut super::EvidenceAccumulator,
    metadata: &ScenarioMetadata,
    execution_id: &ScenarioExecutionId,
) {
    accumulator.start_scenario(execution_id.clone(), &tags_for(metadata));
    accumulator.observe_fixture_step(execution_id, "the local fixture project evidence-fixture");
    accumulator
        .record_completion(
            execution_id,
            completion(
                metadata,
                CapabilityExecutionDecision::for_test(execution_id.clone(), Vec::new()),
            ),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    accumulator.finish_scenario(execution_id);
}

#[test]
fn outline_rows_keep_distinct_running_completion_and_report_identities() {
    let scenario_id = "runtime-outline-evidence-001";
    let metadata = outline_metadata(scenario_id);
    let mut accumulator = accumulator_for_metadata(metadata.clone());
    assert_eq!(accumulator.runnable_plans().len(), 2);

    complete_row(
        &mut accumulator,
        &metadata,
        &row(scenario_id, "second-case"),
    );
    complete_row(&mut accumulator, &metadata, &row(scenario_id, "first-case"));
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(report.scenarios().len(), 2);
    assert_eq!(
        report
            .scenarios()
            .iter()
            .map(|record| { record.execution_id().case_id().unwrap().as_str() })
            .collect::<Vec<_>>(),
        ["first-case", "second-case"]
    );
    assert!(
        report
            .scenarios()
            .iter()
            .all(|record| record.outcome() == ScenarioOutcome::Passed)
    );
}

#[test]
fn an_unselected_outline_row_is_retained_as_a_red_terminal() {
    let scenario_id = "runtime-outline-missing-001";
    let metadata = outline_metadata(scenario_id);
    let mut accumulator = accumulator_for_metadata(metadata.clone());
    complete_row(&mut accumulator, &metadata, &row(scenario_id, "first-case"));
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(report.scenarios().len(), 2);
    let missing = report
        .scenarios()
        .iter()
        .find(|record| {
            record
                .execution_id()
                .case_id()
                .is_some_and(|case_id| case_id.as_str() == "second-case")
        })
        .unwrap();
    assert_eq!(missing.outcome(), ScenarioOutcome::Failed);
    assert_eq!(missing.outcome_record().attempt(), 0);
}

#[test]
fn one_outline_rows_completion_cannot_satisfy_another_row() {
    let scenario_id = "runtime-outline-binding-001";
    let metadata = outline_metadata(scenario_id);
    let first = row(scenario_id, "first-case");
    let second = row(scenario_id, "second-case");
    let mut accumulator = accumulator_for_metadata(metadata.clone());
    accumulator.start_scenario(second.clone(), &tags_for(&metadata));

    let error = accumulator
        .record_completion(
            &second,
            completion(
                &metadata,
                CapabilityExecutionDecision::for_test(first, Vec::new()),
            ),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap_err();
    assert!(error.contains("changed its exact capability decision"));
}

#[test]
fn every_outline_plan_is_consumed_at_most_once() {
    let scenario_id = "runtime-outline-plan-001";
    let metadata = outline_metadata(scenario_id);
    let collector =
        ScenarioEvidenceCollector::for_test(accumulator_for_metadata(metadata)).unwrap();
    let first = row(scenario_id, "first-case");
    let second = row(scenario_id, "second-case");

    let first_plan = collector.take_scenario_plan(&first).unwrap();
    let second_plan = collector.take_scenario_plan(&second).unwrap();
    assert_eq!(first_plan.execution_id(), &first);
    assert_eq!(second_plan.execution_id(), &second);
    let error = collector.take_scenario_plan(&first).unwrap_err();
    assert!(error.contains("already consumed"));
}
