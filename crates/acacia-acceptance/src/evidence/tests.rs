use acacia_validation::{
    EvidenceDigest, OracleClass, OracleIndependence, RequirementCriticality, RequirementId,
    ValidationOutcome,
};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use super::*;
use crate::{
    fixture::fixture_content_digest, AcceptanceEnvironment, ExecutionClass, FixedTimestep,
    FixtureFileIdentity, FixtureIdentity, FixtureSourceKind, GherkinScenarioId, RandomnessControl,
    ScenarioDeterminism,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) fn metadata(scenario_id: &str) -> ScenarioMetadata {
    metadata_for_class(scenario_id, ExecutionClass::Deterministic)
}

fn metadata_for_class(scenario_id: &str, execution_class: ExecutionClass) -> ScenarioMetadata {
    ScenarioMetadata {
        source_path: PathBuf::from("evidence-fixture.feature"),
        source_line: 1,
        feature: "Evidence fixture".to_owned(),
        scenario: "Evidence scenario".to_owned(),
        scenario_id: GherkinScenarioId::parse(scenario_id).unwrap(),
        requirement_id: RequirementId::parse("runtime.evidence.test").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::StateTransition,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        environment: AcceptanceEnvironment::Headless,
        execution_class,
        determinism: determinism(),
    }
}

pub(super) fn tags(scenario_id: &str) -> Vec<String> {
    tags_for_class(scenario_id, ExecutionClass::Deterministic)
}

fn tags_for_class(scenario_id: &str, execution_class: ExecutionClass) -> Vec<String> {
    vec![
        format!("scenario:{scenario_id}"),
        "requirement:runtime.evidence.test".to_owned(),
        "criticality:required".to_owned(),
        "oracle:state-transition".to_owned(),
        "independence:independently-derived".to_owned(),
        "environment:headless".to_owned(),
        execution_class.tag().to_owned(),
        "randomness:none".to_owned(),
        "timestep:1/60".to_owned(),
    ]
}

fn fixture() -> FixtureIdentity {
    let files = vec![FixtureFileIdentity {
        relative_path: "acacia.toml".to_owned(),
        permission_mode: 0o644,
        byte_length: 15,
        content_digest: EvidenceDigest::from_bytes(b"[project]\nname\n"),
        contents: b"[project]\nname\n".to_vec(),
    }];
    FixtureIdentity {
        name: "evidence-fixture".to_owned(),
        source_kind: FixtureSourceKind::Local,
        source_path: PathBuf::from("/fixtures/evidence-fixture"),
        content_digest: fixture_content_digest(&files),
        files,
    }
}

pub(super) fn fixtures(scenario_id: &str) -> BTreeMap<String, FixtureIdentity> {
    BTreeMap::from([(scenario_id.to_owned(), fixture())])
}

fn automated_envelope(report: EvidenceReport) -> AutomatedEvidenceEnvelope {
    let subject = AutomatedRunSubject::new(
        ExecutionClass::Deterministic,
        EvidenceDigest::from_bytes(b"runner"),
        EvidenceDigest::from_bytes(b"features"),
        EvidenceDigest::from_bytes(b"fixtures"),
        "repository-revision",
    );
    let run = acacia_validation::RunIdentity::new(
        "evidence-output-test",
        subject.digest(),
        "acceptance runner",
        "headless",
        test_run_provenance(EvidenceDigest::from_bytes(b"acceptance test catalog")),
    )
    .unwrap();
    AutomatedEvidenceEnvelope::new(report, run, subject).unwrap()
}

pub(super) fn observe_fixture_step(accumulator: &mut EvidenceAccumulator, scenario_id: &str) {
    accumulator.observe_fixture_step(
        &tags(scenario_id),
        "the local fixture project evidence-fixture",
    );
}

pub(super) fn completed_report(
    scenario_id: &str,
    outcome: ValidationOutcome,
    reason: &str,
) -> EvidenceReport {
    EvidenceReport::new(
        ExecutionClass::Deterministic,
        vec![ScenarioEvidence {
            scenario_id: scenario_id.to_owned(),
            requirement_id: RequirementId::parse("runtime.evidence.test").unwrap(),
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            oracle_independence: OracleIndependence::IndependentlyDerived,
            environment: AcceptanceEnvironment::Headless,
            execution_class: ExecutionClass::Deterministic,
            determinism: determinism(),
            fixture: fixture(),
            outcome,
            duration_ms: 17,
            reason: reason.to_owned(),
        }],
    )
    .unwrap()
}

fn determinism() -> ScenarioDeterminism {
    ScenarioDeterminism {
        randomness: Some(RandomnessControl::None),
        fixed_timestep: Some(FixedTimestep::parse("1/60").unwrap()),
    }
}

mod format_cases;
mod runtime_determinism;

#[test]
fn zero_selected_scenarios_is_an_aggregation_failure() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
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
fn evidence_accumulator_completes_only_its_exact_execution_partition() {
    let deterministic_id = "runtime-evidence-deterministic-001";
    let gpu_id = "runtime-evidence-gpu-001";
    let inventory = vec![
        metadata_for_class(deterministic_id, ExecutionClass::Deterministic),
        metadata_for_class(gpu_id, ExecutionClass::Gpu),
    ];
    let resolved = BTreeMap::from([
        (deterministic_id.to_owned(), fixture()),
        (gpu_id.to_owned(), fixture()),
    ]);
    let mut accumulator =
        EvidenceAccumulator::new(inventory, resolved, ExecutionClass::Deterministic).unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(deterministic_id), started);
    observe_fixture_step(&mut accumulator, deterministic_id);
    accumulator.finish_scenario(&tags(deterministic_id), started + Duration::from_millis(1));
    accumulator.run_finished = true;

    let report = accumulator.finish().unwrap();
    assert_eq!(report.execution_class(), ExecutionClass::Deterministic);
    assert_eq!(report.scenarios().len(), 1);
    assert_eq!(report.scenarios()[0].scenario_id, deterministic_id);
}

#[test]
fn evidence_accumulator_rejects_missing_same_class_and_other_class_events() {
    let first = "runtime-evidence-first-001";
    let second = "runtime-evidence-second-001";
    let gpu = "runtime-evidence-gpu-001";
    let inventory = vec![
        metadata(first),
        metadata(second),
        metadata_for_class(gpu, ExecutionClass::Gpu),
    ];
    let resolved = BTreeMap::from([
        (first.to_owned(), fixture()),
        (second.to_owned(), fixture()),
        (gpu.to_owned(), fixture()),
    ]);
    let mut incomplete = EvidenceAccumulator::new(
        inventory.clone(),
        resolved.clone(),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();
    incomplete.start_scenario(&tags(first), started);
    observe_fixture_step(&mut incomplete, first);
    incomplete.finish_scenario(&tags(first), started + Duration::from_millis(1));
    incomplete.run_finished = true;
    let error = incomplete
        .finish()
        .expect_err("omitted scenarios in the same class must fail");
    assert!(error.to_string().contains(second));

    let mut wrong_class =
        EvidenceAccumulator::new(inventory, resolved, ExecutionClass::Deterministic).unwrap();
    wrong_class.start_scenario(&tags_for_class(gpu, ExecutionClass::Gpu), Instant::now());
    wrong_class.run_finished = true;
    assert!(wrong_class
        .finish()
        .unwrap_err()
        .to_string()
        .contains("absent from validated metadata"));
}

#[test]
fn duplicate_runtime_evidence_is_an_aggregation_failure() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    observe_fixture_step(&mut accumulator, scenario_id);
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
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();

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
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    observe_fixture_step(&mut accumulator, scenario_id);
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
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    observe_fixture_step(&mut accumulator, scenario_id);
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
fn evidence_accumulator_rejects_missing_fixture_identity() {
    let error = EvidenceAccumulator::new(
        vec![metadata("runtime-evidence-001")],
        BTreeMap::new(),
        ExecutionClass::Deterministic,
    )
    .expect_err("fixture omission must fail before execution");
    assert!(error.contains("has no resolved fixture identity"));
}

#[test]
fn evidence_accumulator_rejects_fixture_for_unknown_scenario() {
    let scenario_id = "runtime-evidence-001";
    let mut resolved = fixtures(scenario_id);
    resolved.insert("runtime-evidence-002".to_owned(), fixture());
    let error = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        resolved,
        ExecutionClass::Deterministic,
    )
    .expect_err("unbound fixture identity must fail before execution");
    assert!(error.contains("references unknown scenario"));
}

#[test]
fn runtime_fixture_omission_is_an_aggregation_failure() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    accumulator.finish_scenario(&tags(scenario_id), started + Duration::from_millis(1));
    accumulator.run_finished = true;

    let error = accumulator
        .finish()
        .expect_err("runtime fixture omission must fail evidence aggregation");
    assert!(error
        .to_string()
        .contains("started 0 fixture-selection steps"));
}

#[test]
fn runtime_fixture_substitution_is_an_aggregation_failure() {
    let scenario_id = "runtime-evidence-001";
    let mut accumulator = EvidenceAccumulator::new(
        vec![metadata(scenario_id)],
        fixtures(scenario_id),
        ExecutionClass::Deterministic,
    )
    .unwrap();
    let started = Instant::now();
    accumulator.start_scenario(&tags(scenario_id), started);
    accumulator.observe_fixture_step(
        &tags(scenario_id),
        "the local fixture project substituted-fixture",
    );
    accumulator.finish_scenario(&tags(scenario_id), started + Duration::from_millis(1));
    accumulator.run_finished = true;

    let error = accumulator
        .finish()
        .expect_err("runtime fixture substitution must fail evidence aggregation");
    assert!(error
        .to_string()
        .contains("executed local fixture `substituted-fixture`"));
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
    let fresh = automated_envelope(fresh);
    output.publish(&fresh).unwrap();
    let parsed = AutomatedEvidenceEnvelope::parse(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        parsed.report().scenarios()[0].outcome,
        ValidationOutcome::Failed
    );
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
