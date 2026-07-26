use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use acacia_validation::{
    OracleClass, OracleIndependence, RequirementCriticality, RequirementId, ValidationOutcome,
};

use super::*;
use crate::{AcceptanceEnvironment, ExecutionClass};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn metadata(scenario_id: &str) -> ScenarioMetadata {
    ScenarioMetadata {
        source_path: PathBuf::from("evidence-fixture.feature"),
        source_line: 1,
        feature: "Evidence fixture".to_owned(),
        scenario: "Evidence scenario".to_owned(),
        scenario_id: scenario_id.to_owned(),
        requirement_id: RequirementId::parse("runtime.evidence.test").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::StateTransition,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        environment: AcceptanceEnvironment::Headless,
        execution_class: ExecutionClass::Deterministic,
    }
}

fn tags(scenario_id: &str) -> Vec<String> {
    vec![
        format!("scenario:{scenario_id}"),
        "requirement:runtime.evidence.test".to_owned(),
        "criticality:required".to_owned(),
        "oracle:state-transition".to_owned(),
        "independence:independently-derived".to_owned(),
        "environment:headless".to_owned(),
        "deterministic".to_owned(),
    ]
}

fn completed_report(scenario_id: &str, outcome: ValidationOutcome, reason: &str) -> EvidenceReport {
    EvidenceReport::new(vec![ScenarioEvidence {
        scenario_id: scenario_id.to_owned(),
        requirement_id: RequirementId::parse("runtime.evidence.test").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::StateTransition,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        environment: AcceptanceEnvironment::Headless,
        execution_class: ExecutionClass::Deterministic,
        outcome,
        duration_ms: 17,
        reason: reason.to_owned(),
    }])
    .unwrap()
}

#[test]
fn evidence_format_round_trips_escaped_fields_and_marker_counts() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "passed\twith newline\nand Unicode λ",
    );
    let encoded = report.encode();
    assert_eq!(EvidenceReport::parse(&encoded).unwrap(), report);
    assert_eq!(
        report.marker(),
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=1 failed=0 skipped=0"
    );
}

#[test]
fn evidence_parser_rejects_duplicate_scenario_records() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let scenario_line = encoded
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap();
    let duplicated = encoded.replace("summary\t", &format!("{scenario_line}\nsummary\t"));
    let error =
        EvidenceReport::parse(&duplicated).expect_err("duplicate evidence records must fail");
    assert!(error.contains("duplicate or out of order"));
}

#[test]
fn evidence_parser_rejects_noncanonical_percent_encoding() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "line one\nline two",
    );
    let encoded = report.encode();
    let lowercase_escape = encoded.replacen("%0A", "%0a", 1);
    let over_encoded = encoded.replacen("runtime-evidence-001", "%72untime-evidence-001", 1);

    assert!(EvidenceReport::parse(&lowercase_escape)
        .unwrap_err()
        .contains("canonical percent encoding"));
    assert!(EvidenceReport::parse(&over_encoded)
        .unwrap_err()
        .contains("canonical percent encoding"));
}

#[test]
fn evidence_parser_rejects_unknown_qualification_values() {
    let report = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Passed,
        "completed",
    );
    let encoded = report.encode();
    let unknown_criticality = encoded.replacen("\trequired\t", "\tmandatory\t", 1);
    let unknown_independence =
        encoded.replacen("\tindependently-derived\t", "\tself-confirming\t", 1);

    assert!(EvidenceReport::parse(&unknown_criticality)
        .unwrap_err()
        .contains("invalid requirement criticality"));
    assert!(EvidenceReport::parse(&unknown_independence)
        .unwrap_err()
        .contains("invalid oracle independence"));
}

#[test]
fn zero_selected_scenarios_is_an_aggregation_failure() {
    let mut accumulator = EvidenceAccumulator::new(vec![metadata("runtime-evidence-001")]).unwrap();
    accumulator.run_finished = true;
    let error = accumulator
        .finish()
        .expect_err("zero selected scenarios must fail");
    assert!(error.to_string().contains("zero scenarios were selected"));
    assert_eq!(
        error.marker(),
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=0 passed=0 failed=0 skipped=0"
    );
}

#[test]
fn duplicate_runtime_evidence_is_an_aggregation_failure() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(vec![metadata(scenario_id)]).unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    accumulator.start_scenario(&tags(scenario_id), started);
    accumulator.finish_scenario(&tags(scenario_id), started + Duration::from_millis(1));
    accumulator.run_finished = true;
    let error = accumulator
        .finish()
        .expect_err("duplicate runtime records must fail");
    assert!(error
        .to_string()
        .contains("duplicate scenario evidence start"));
    assert_eq!(
        error.marker(),
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=2 passed=1 failed=0 skipped=0"
    );
}

#[test]
fn conflicting_runtime_metadata_is_an_aggregation_failure() {
    let scenario_id = "runtime-evidence-001";
    let mut runtime_tags = tags(scenario_id);
    runtime_tags.push("requirement:runtime.evidence.changed".to_owned());
    runtime_tags.push("gpu".to_owned());
    let mut accumulator = EvidenceAccumulator::new(vec![metadata(scenario_id)]).unwrap();

    accumulator.start_scenario(&runtime_tags, Instant::now());
    accumulator.run_finished = true;

    let error = accumulator
        .finish()
        .expect_err("runtime metadata drift must fail evidence aggregation");
    assert!(error.to_string().contains("does not exactly match"));
    assert_eq!(
        error.marker(),
        "ACACIA_ACCEPTANCE_FINAL_V1 selected=1 passed=0 failed=0 skipped=0"
    );
}

#[test]
fn failed_scenario_is_reported_once_and_fails_the_summary() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(vec![metadata(scenario_id)]).unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    accumulator.fail_scenario(
        &tags(scenario_id),
        "negative control injected a failure".to_owned(),
    );
    accumulator.finish_scenario(&tags(scenario_id), started + Duration::from_millis(9));
    accumulator.run_finished = true;

    let report = accumulator.finish().unwrap();
    assert_eq!(report.summary().selected, 1);
    assert_eq!(report.summary().failed, 1);
    assert!(!report.is_success());
    assert_eq!(report.scenarios()[0].outcome, ValidationOutcome::Failed);
    assert_eq!(report.scenarios()[0].duration_ms, 9);
    assert!(report.scenarios()[0].reason.contains("negative control"));
}

#[test]
fn skipped_scenario_is_reported_and_fails_the_summary() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(vec![metadata(scenario_id)]).unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    accumulator.skip_scenario(
        &tags(scenario_id),
        "negative control skipped a step".to_owned(),
    );
    accumulator.finish_scenario(&tags(scenario_id), started + Duration::from_millis(3));
    accumulator.run_finished = true;

    let report = accumulator.finish().unwrap();
    assert_eq!(report.summary().skipped, 1);
    assert!(!report.is_success());
    assert_eq!(report.scenarios()[0].outcome, ValidationOutcome::Skipped);
}

#[test]
fn stale_output_is_removed_and_replaced_by_fresh_failure_evidence() {
    let directory = unique_temp_directory();
    fs::create_dir(&directory).unwrap();
    let path = directory.join("evidence.tsv");
    fs::write(&path, "stale passing evidence").unwrap();

    let output = EvidenceOutput::prepare(path.clone()).unwrap();
    assert!(
        !path.exists(),
        "prepare must remove stale evidence before execution"
    );
    let fresh = completed_report(
        "runtime-evidence-001",
        ValidationOutcome::Failed,
        "fresh failure",
    );
    output.publish(&fresh).unwrap();
    let parsed = EvidenceReport::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(parsed.scenarios()[0].outcome, ValidationOutcome::Failed);
    assert!(!parsed.encode().contains("stale"));

    fs::remove_file(path).unwrap();
    fs::remove_dir(directory).unwrap();
}

fn unique_temp_directory() -> PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "acacia-acceptance-evidence-{}-{sequence}",
        std::process::id()
    ))
}
