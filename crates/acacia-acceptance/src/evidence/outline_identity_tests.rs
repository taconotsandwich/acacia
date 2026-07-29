use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use acacia_validation::ValidationOutcome;

use super::{
    tests::{fixtures, metadata, tags, target},
    *,
};
use crate::{
    default_local_fixtures_path, default_shared_samples_path, identify_fixture_source,
    AcceptanceEnvironment, FixtureSourceKind, FixtureWorkspace, GherkinScenarioId, ScenarioCaseId,
    ScenarioCaseMetadata, ScenarioExecutionId,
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

fn accumulator(scenario_id: &str) -> EvidenceAccumulator {
    let metadata = outline_metadata(scenario_id);
    let partition = ExecutionPartition::from_metadata(
        std::slice::from_ref(&metadata),
        target(AcceptanceEnvironment::Headless),
    )
    .unwrap();
    EvidenceAccumulator::new(vec![metadata], fixtures(scenario_id), partition).unwrap()
}

fn complete_row(
    accumulator: &mut EvidenceAccumulator,
    scenario_id: &str,
    case_id: &str,
    started: Instant,
) {
    let execution_id = row(scenario_id, case_id);
    accumulator.start_scenario(execution_id.clone(), &tags(scenario_id), started);
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
    accumulator
        .record_teardown(&execution_id, ScenarioTeardownReport::successful_for_test())
        .unwrap();
    accumulator.finish_scenario(&execution_id, started + Duration::from_millis(1));
}

#[test]
fn outline_rows_have_distinct_expected_running_completed_and_teardown_keys() {
    let scenario_id = "runtime-outline-evidence-001";
    let mut accumulator = accumulator(scenario_id);
    assert_eq!(
        accumulator
            .expected
            .keys()
            .map(ToString::to_string)
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([
            format!("{scenario_id}[first-case]"),
            format!("{scenario_id}[second-case]"),
        ])
    );

    let started = Instant::now();
    complete_row(&mut accumulator, scenario_id, "second-case", started);
    complete_row(&mut accumulator, scenario_id, "first-case", started);

    assert!(accumulator.running.is_empty());
    assert!(accumulator.pending_teardowns.is_empty());
    assert_eq!(accumulator.completed.len(), 2);
    assert!(accumulator
        .completed
        .contains_key(&row(scenario_id, "first-case")));
    assert!(accumulator
        .completed
        .contains_key(&row(scenario_id, "second-case")));

    accumulator.run_finished = true;
    let report = accumulator.finish().unwrap();
    assert_eq!(
        report
            .scenarios()
            .iter()
            .map(|scenario| scenario.case_id.as_ref().unwrap().as_str())
            .collect::<Vec<_>>(),
        ["first-case", "second-case"]
    );
    assert_eq!(EvidenceReport::parse(&report.encode()).unwrap(), report);
}

#[test]
fn missing_duplicate_and_unexpected_row_identities_each_fail_closed() {
    let scenario_id = "runtime-outline-evidence-001";
    let started = Instant::now();

    let mut missing = accumulator(scenario_id);
    complete_row(&mut missing, scenario_id, "first-case", started);
    missing.run_finished = true;
    let error = missing.finish().unwrap_err().to_string();
    assert!(error.contains("second-case"), "{error}");
    assert!(
        error.contains("did not complete required identities"),
        "{error}"
    );

    let mut duplicate = accumulator(scenario_id);
    let first = row(scenario_id, "first-case");
    duplicate.start_scenario(first.clone(), &tags(scenario_id), started);
    duplicate.start_scenario(first, &tags(scenario_id), started);
    duplicate.run_finished = true;
    let error = duplicate.finish().unwrap_err().to_string();
    assert!(
        error.contains("duplicate scenario evidence start"),
        "{error}"
    );
    assert!(error.contains("first-case"), "{error}");

    let mut unexpected = accumulator(scenario_id);
    unexpected.start_scenario(
        row(scenario_id, "unreviewed-case"),
        &tags(scenario_id),
        started,
    );
    unexpected.run_finished = true;
    let error = unexpected.finish().unwrap_err().to_string();
    assert!(error.contains("absent from validated metadata"), "{error}");
    assert!(error.contains("unreviewed-case"), "{error}");
}

#[test]
fn teardown_for_one_row_cannot_satisfy_another_row() {
    let scenario_id = "runtime-outline-evidence-001";
    let mut accumulator = accumulator(scenario_id);
    let first = row(scenario_id, "first-case");
    let second = row(scenario_id, "second-case");
    accumulator
        .record_teardown(&first, ScenarioTeardownReport::successful_for_test())
        .unwrap();
    let started = Instant::now();
    accumulator.start_scenario(second.clone(), &tags(scenario_id), started);
    accumulator.observe_fixture_step(&second, "the local fixture project evidence-fixture");
    accumulator.finish_scenario(&second, started + Duration::from_millis(1));

    assert!(accumulator.pending_teardowns.contains_key(&first));
    assert_eq!(
        accumulator.completed[&second].outcome,
        ValidationOutcome::Failed
    );
    assert!(accumulator.completed[&second]
        .reason
        .contains("teardown evidence was not recorded"));
}

#[test]
fn collector_catalogues_one_fixture_source_but_plans_a_fresh_workspace_per_row() {
    let scenario_id = "runtime-outline-evidence-001";
    let metadata = outline_metadata(scenario_id);
    let partition = ExecutionPartition::from_metadata(
        std::slice::from_ref(&metadata),
        target(AcceptanceEnvironment::Headless),
    )
    .unwrap();
    let fixture = identify_fixture_source(
        "falling_body",
        FixtureSourceKind::Local,
        &default_local_fixtures_path(),
        &default_shared_samples_path(),
    )
    .unwrap();
    let collector = ScenarioEvidenceCollector::new(
        vec![metadata],
        BTreeMap::from([(scenario_id.to_owned(), fixture)]),
        partition,
    )
    .unwrap();
    let first = collector
        .scenario_plan(&row(scenario_id, "first-case"))
        .unwrap();
    let second = collector
        .scenario_plan(&row(scenario_id, "second-case"))
        .unwrap();
    assert_eq!(first.fixture(), second.fixture());

    let first_workspace = FixtureWorkspace::copy_from_identity(first.fixture()).unwrap();
    let second_workspace = FixtureWorkspace::copy_from_identity(second.fixture()).unwrap();
    assert_ne!(
        first_workspace.scenario_root(),
        second_workspace.scenario_root()
    );
    first_workspace.remove().unwrap();
    second_workspace.remove().unwrap();
}

#[test]
fn collector_rejects_a_plan_lookup_for_an_unreviewed_row() {
    let scenario_id = "runtime-outline-evidence-001";
    let metadata = outline_metadata(scenario_id);
    let partition = ExecutionPartition::from_metadata(
        std::slice::from_ref(&metadata),
        target(AcceptanceEnvironment::Headless),
    )
    .unwrap();
    let collector =
        ScenarioEvidenceCollector::new(vec![metadata], fixtures(scenario_id), partition).unwrap();
    let error = collector
        .scenario_plan(&row(scenario_id, "unreviewed-case"))
        .unwrap_err();
    assert!(error.contains("unreviewed-case"), "{error}");
}
