use std::{
    collections::BTreeSet,
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use acacia_validation::{
    EvidenceDefinitionId, EvidenceDigest, OracleClass, OracleId, OracleIndependence,
    RequirementCriticality, RequirementId,
};

use super::{accumulator::EvidenceSeed, *};
use crate::{
    AcceptanceEnvironment, AutomationMode, CapabilityExecutionDecision, ClockControl,
    ExecutionTarget, FixedTimestep, FixtureFileIdentity, FixtureIdentity, FixtureSourceKind,
    GherkinScenarioId, InstalledAdapterReport, InstalledClockControl, InstalledRandomnessControl,
    RandomnessControl, ScenarioAdapter, ScenarioCapability, ScenarioExecutionId, ScenarioMetadata,
    ScenarioReviewStatus, ScenarioTeardownReport,
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy},
    fixture::fixture_content_digest,
    scenario::ScenarioCompletionDraft,
};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);
const TEST_WORKSPACE_ROOT: &str = "/workspaces/evidence-fixture";

pub(super) fn metadata(scenario_id: &str) -> ScenarioMetadata {
    metadata_for_environment(scenario_id, AcceptanceEnvironment::Headless)
}

fn metadata_for_environment(
    scenario_id: &str,
    environment: AcceptanceEnvironment,
) -> ScenarioMetadata {
    ScenarioMetadata {
        source_path: PathBuf::from("evidence-fixture.feature"),
        source_line: 1,
        feature: "Evidence fixture".to_owned(),
        scenario: "Evidence scenario".to_owned(),
        scenario_id: GherkinScenarioId::parse(scenario_id).unwrap(),
        cases: Vec::new(),
        requirement_id: RequirementId::parse("runtime.evidence.test").unwrap(),
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::StateTransition,
        oracle_independence: OracleIndependence::IndependentlyDerived,
        automation: AutomationMode::Automated,
        clock: clock(),
        randomness: RandomnessControl::None,
        environment,
        platform_target: None,
        adapters: BTreeSet::from([ScenarioAdapter::RuntimePlay]),
        capabilities: BTreeSet::new(),
    }
}

pub(super) fn tags(scenario_id: &str) -> Vec<String> {
    tags_for(&metadata(scenario_id))
}

pub(super) fn tags_for(metadata: &ScenarioMetadata) -> Vec<String> {
    let mut tags = vec![
        format!("scenario:{}", metadata.scenario_id),
        format!("requirement:{}", metadata.requirement_id),
        "criticality:required".to_owned(),
        "oracle:state-transition".to_owned(),
        "independence:independently-derived".to_owned(),
        "automation:automated".to_owned(),
        "randomness:none".to_owned(),
        "timestep:1/60".to_owned(),
        format!("environment:{}", metadata.environment),
    ];
    tags.extend(
        metadata
            .adapters
            .iter()
            .map(|adapter| format!("adapter:{}", adapter.as_str())),
    );
    tags.extend(
        metadata
            .capabilities
            .iter()
            .map(|capability| format!("capability:{}", capability.as_str())),
    );
    tags
}

pub(super) const fn target(environment: AcceptanceEnvironment) -> ExecutionTarget {
    ExecutionTarget::new(AutomationMode::Automated, environment)
}

fn evidence_policy() -> ScenarioEvidencePolicy {
    let id = ObservationId::parse("scenario.result").unwrap();
    let contract = ObservationContract::new(
        id.clone(),
        ObservationRequirement::Required,
        ObservationUnit::Unitless,
        ObservationExpectation::Exact(ObservationValue::Bool(true)),
        ExpectedValueAuthority::reviewed_literal(EvidenceDigest::from_bytes(b"test authority")),
    )
    .unwrap();
    ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.runtime-evidence").unwrap(),
        OracleId::parse("oracle.runtime-evidence").unwrap(),
        vec![id],
        ObservationSetContract::new(vec![contract]).unwrap(),
        Vec::new(),
    )
    .unwrap()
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

fn seed_for_execution(
    metadata: &ScenarioMetadata,
    execution_id: ScenarioExecutionId,
    review_status: ScenarioReviewStatus,
) -> EvidenceSeed {
    EvidenceSeed {
        authority: ScenarioEvidenceAuthority::for_test(
            execution_id,
            metadata.clone(),
            evidence_policy(),
            review_status,
        ),
        fixture: Some(fixture()),
        fixture_selection_step_expected: true,
    }
}

fn available_decision(metadata: &ScenarioMetadata) -> CapabilityExecutionDecision {
    CapabilityExecutionDecision::for_test(
        metadata.execution_ids().into_iter().next().unwrap(),
        Vec::new(),
    )
}

pub(super) fn accumulator(metadata: ScenarioMetadata) -> EvidenceAccumulator {
    accumulator_for_metadata(metadata)
}

pub(super) fn accumulator_for_metadata(metadata: ScenarioMetadata) -> EvidenceAccumulator {
    let execution_ids = metadata.execution_ids();
    let seeds = execution_ids
        .iter()
        .cloned()
        .map(|execution_id| {
            seed_for_execution(&metadata, execution_id, ScenarioReviewStatus::Approved)
        })
        .collect();
    let decisions = execution_ids
        .into_iter()
        .map(|execution_id| CapabilityExecutionDecision::for_test(execution_id, Vec::new()))
        .collect();
    EvidenceAccumulator::for_test(ExecutionTarget::from_metadata(&metadata), seeds, decisions)
        .unwrap()
}

pub(super) fn completion(
    metadata: &ScenarioMetadata,
    decision: CapabilityExecutionDecision,
) -> ScenarioCompletionDraft {
    let installed_clock = match metadata.clock {
        ClockControl::None => InstalledClockControl::None,
        ClockControl::Fixed(timestep) => InstalledClockControl::FixedSeconds {
            seconds_bits: crate::scenario::fixed_timestep_seconds(timestep)
                .unwrap()
                .to_bits(),
        },
        ClockControl::Wall => InstalledClockControl::Wall,
    };
    let installed_randomness = match metadata.randomness {
        RandomnessControl::None => InstalledRandomnessControl::None,
        RandomnessControl::Seed(seed) => InstalledRandomnessControl::Seed(seed),
    };
    let workspace_root = PathBuf::from(TEST_WORKSPACE_ROOT);
    ScenarioCompletionDraft {
        workspace_root: Some(workspace_root.clone()),
        installed_adapters: vec![InstalledAdapterReport::observed_for_test(
            ScenarioAdapter::RuntimePlay,
            workspace_root,
            InstalledAdapterReport::SHARED_SCENARIO_WORKSPACE,
            installed_clock,
            installed_randomness,
        )],
        capability_decision: decision,
        observations: vec![ObservedObservation::new(
            ObservationId::parse("scenario.result").unwrap(),
            ObservationUnit::Unitless,
            ObservationValue::Bool(true),
        )],
        artifacts: ScenarioArtifactSet::default(),
        negative_controls: Vec::new(),
        failures: Vec::new(),
        skips: Vec::new(),
        duration: Duration::from_millis(metadata.source_line as u64 + 4),
    }
}

fn complete(accumulator: &mut EvidenceAccumulator, metadata: &ScenarioMetadata) {
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let decision = available_decision(metadata);
    accumulator.start_scenario(execution_id.clone(), &tags_for(metadata));
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
    accumulator
        .record_completion(
            &execution_id,
            completion(metadata, decision),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    accumulator.finish_scenario(&execution_id);
}

fn outcome(report: &AutomatedEvidenceReport) -> &super::outcome::ScenarioOutcomeRecord {
    report.scenarios()[0].outcome_record()
}

#[test]
fn completion_handoff_becomes_one_typed_passed_record() {
    let metadata = metadata("runtime-evidence-001");
    let mut accumulator = accumulator(metadata.clone());
    complete(&mut accumulator, &metadata);
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert!(report.is_success());
    assert_eq!(report.summary().selected(), 1);
    assert_eq!(outcome(&report).outcome(), ScenarioOutcome::Passed);
    assert_eq!(outcome(&report).attempt(), 1);
    assert_eq!(outcome(&report).raw_observations().len(), 1);
    assert!(outcome(&report).teardown().is_success());
}

#[test]
fn approved_inputs_only_require_declared_fixture_selection_steps() {
    let programmatic_metadata = metadata("runtime-evidence-programmatic-001");
    let execution_id = programmatic_metadata
        .execution_ids()
        .into_iter()
        .next()
        .unwrap();
    let mut seed = seed_for_execution(
        &programmatic_metadata,
        execution_id.clone(),
        ScenarioReviewStatus::Approved,
    );
    seed.fixture = None;
    seed.fixture_selection_step_expected = false;
    let decision = available_decision(&programmatic_metadata);
    let mut accumulator = EvidenceAccumulator::for_test(
        target(AcceptanceEnvironment::Headless),
        vec![seed],
        vec![decision.clone()],
    )
    .unwrap();
    let plans = accumulator.runnable_plans();
    assert_eq!(plans.len(), 1);
    assert!(plans[0].1.is_none());

    accumulator.start_scenario(execution_id.clone(), &tags_for(&programmatic_metadata));
    accumulator
        .record_completion(
            &execution_id,
            completion(&programmatic_metadata, decision),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    accumulator.finish_scenario(&execution_id);
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert!(report.is_success());
    assert!(report.scenarios()[0].fixture().is_none());
    assert_eq!(outcome(&report).outcome(), ScenarioOutcome::Passed);

    let fixture_execution_id = ScenarioExecutionId::ordinary(
        GherkinScenarioId::parse("runtime-evidence-catalog-fixture-001").unwrap(),
    );
    let fixture_metadata = metadata("runtime-evidence-catalog-fixture-001");
    let mut fixture_seed = seed_for_execution(
        &fixture_metadata,
        fixture_execution_id.clone(),
        ScenarioReviewStatus::Approved,
    );
    fixture_seed.fixture_selection_step_expected = false;
    let fixture_decision = available_decision(&fixture_metadata);
    let mut fixture_accumulator = EvidenceAccumulator::for_test(
        target(AcceptanceEnvironment::Headless),
        vec![fixture_seed],
        vec![fixture_decision.clone()],
    )
    .unwrap();
    fixture_accumulator.start_scenario(fixture_execution_id.clone(), &tags_for(&fixture_metadata));
    fixture_accumulator
        .record_completion(
            &fixture_execution_id,
            completion(&fixture_metadata, fixture_decision),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    fixture_accumulator.finish_scenario(&fixture_execution_id);
    fixture_accumulator.mark_run_finished();

    let fixture_report = fixture_accumulator.finish().unwrap();
    assert!(fixture_report.is_success());
    assert!(fixture_report.scenarios()[0].fixture().is_some());
    assert_eq!(outcome(&fixture_report).outcome(), ScenarioOutcome::Passed);
}

#[test]
fn missing_completion_is_a_red_record_instead_of_an_omission() {
    let metadata = metadata("runtime-evidence-missing-001");
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let mut accumulator = accumulator(metadata.clone());
    accumulator.start_scenario(execution_id.clone(), &tags_for(&metadata));
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
    accumulator.finish_scenario(&execution_id);
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(report.summary().failed(), 1);
    assert_eq!(outcome(&report).outcome(), ScenarioOutcome::Failed);
    assert_eq!(outcome(&report).attempt(), 0);
    assert!(
        outcome(&report)
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::HarnessContract)
    );
}

#[test]
fn handed_off_completion_without_finished_event_preserves_attempt_evidence() {
    let metadata = metadata("runtime-evidence-unfinished-001");
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let mut accumulator = accumulator(metadata.clone());
    accumulator.start_scenario(execution_id.clone(), &tags_for(&metadata));
    accumulator
        .record_completion(
            &execution_id,
            completion(&metadata, available_decision(&metadata)),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(outcome(&report).outcome(), ScenarioOutcome::Failed);
    assert_eq!(outcome(&report).attempt(), 1);
    assert_eq!(outcome(&report).raw_observations().len(), 1);
    assert!(outcome(&report).teardown().is_success());
    assert!(outcome(&report).failures().iter().any(|failure| matches!(
        failure.view(),
        crate::ScenarioFailureView::HarnessContract { code, .. }
            if code.as_str() == "fixture.selection.missing"
    )));
}

#[test]
fn duplicate_completion_handoffs_are_rejected_before_finalization() {
    let metadata = metadata("runtime-evidence-duplicate-completion-001");
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let mut accumulator = accumulator(metadata.clone());
    accumulator.start_scenario(execution_id.clone(), &tags_for(&metadata));
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
    accumulator
        .record_completion(
            &execution_id,
            completion(&metadata, available_decision(&metadata)),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    let error = accumulator
        .record_completion(
            &execution_id,
            completion(&metadata, available_decision(&metadata)),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap_err();
    assert!(error.contains("recorded more than once"));
}

#[test]
fn disputed_and_capability_terminals_fill_the_exact_target_inventory() {
    use super::model_tests::{failed_gpu_execution_decision, unavailable_gpu_execution_decision};

    let disputed = metadata("runtime-evidence-disputed-001");
    let mut unavailable = metadata("runtime-evidence-unavailable-001");
    unavailable.capabilities.insert(ScenarioCapability::Gpu);
    let mut failed = metadata("runtime-evidence-preflight-failed-001");
    failed.capabilities.insert(ScenarioCapability::Gpu);
    let unavailable_id = unavailable.execution_ids().into_iter().next().unwrap();
    let failed_id = failed.execution_ids().into_iter().next().unwrap();
    let mut accumulator = EvidenceAccumulator::for_test(
        target(AcceptanceEnvironment::Headless),
        vec![
            seed_for_execution(
                &disputed,
                disputed.execution_ids().into_iter().next().unwrap(),
                ScenarioReviewStatus::Disputed,
            ),
            seed_for_execution(
                &unavailable,
                unavailable_id.clone(),
                ScenarioReviewStatus::Approved,
            ),
            seed_for_execution(&failed, failed_id.clone(), ScenarioReviewStatus::Approved),
        ],
        vec![
            unavailable_gpu_execution_decision(unavailable_id),
            failed_gpu_execution_decision(failed_id),
        ],
    )
    .unwrap();
    assert!(accumulator.runnable_plans().is_empty());
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(report.summary().selected(), 3);
    assert_eq!(report.summary().failed(), 1);
    assert_eq!(report.summary().unavailable(), 1);
    assert_eq!(report.summary().disputed(), 1);
}

#[test]
fn an_all_disputed_target_is_a_complete_nonempty_report() {
    let disputed = metadata("runtime-evidence-all-disputed-001");
    let execution_id = disputed.execution_ids().into_iter().next().unwrap();
    let mut accumulator = EvidenceAccumulator::for_test(
        target(AcceptanceEnvironment::Headless),
        vec![seed_for_execution(
            &disputed,
            execution_id,
            ScenarioReviewStatus::Disputed,
        )],
        Vec::new(),
    )
    .unwrap();
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(report.summary().selected(), 1);
    assert_eq!(report.summary().disputed(), 1);
    assert!(!report.is_success());
}

#[test]
fn finish_drains_and_seals_the_collector_state_once() {
    let metadata = metadata("runtime-evidence-sealed-001");
    let mut accumulator = accumulator(metadata.clone());
    complete(&mut accumulator, &metadata);
    accumulator.mark_run_finished();
    accumulator.finish().unwrap();

    let error = accumulator.finish().unwrap_err();
    assert!(error.to_string().contains("finished more than once"));
}

#[test]
fn completion_handoff_cannot_mutate_a_sealed_accumulator() {
    let metadata = metadata("runtime-evidence-sealed-completion-001");
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let mut accumulator = accumulator(metadata.clone());
    accumulator.mark_run_finished();
    accumulator.finish().unwrap();

    let error = accumulator
        .record_completion(
            &execution_id,
            completion(&metadata, available_decision(&metadata)),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap_err();
    assert!(error.contains("sealed evidence accumulator"));
}

#[test]
fn runtime_tag_drift_is_retained_as_structured_red_evidence() {
    let metadata = metadata("runtime-evidence-tags-001");
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let mut runtime_tags = tags_for(&metadata);
    runtime_tags.retain(|tag| tag != "automation:automated");
    runtime_tags.push("automation:manual".to_owned());
    let mut accumulator = accumulator(metadata.clone());
    accumulator.start_scenario(execution_id.clone(), &runtime_tags);
    accumulator.observe_fixture_step(&execution_id, "the local fixture project evidence-fixture");
    accumulator
        .record_completion(
            &execution_id,
            completion(&metadata, available_decision(&metadata)),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    accumulator.finish_scenario(&execution_id);
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert_eq!(outcome(&report).outcome(), ScenarioOutcome::Failed);
    assert!(
        outcome(&report)
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::HarnessContract)
    );
}

#[test]
fn fixture_substitution_is_a_typed_fixture_binding_failure() {
    let metadata = metadata("runtime-evidence-fixture-001");
    let execution_id = metadata.execution_ids().into_iter().next().unwrap();
    let mut accumulator = accumulator(metadata.clone());
    accumulator.start_scenario(execution_id.clone(), &tags_for(&metadata));
    accumulator.observe_fixture_step(
        &execution_id,
        "the local fixture project substituted-fixture",
    );
    accumulator
        .record_completion(
            &execution_id,
            completion(&metadata, available_decision(&metadata)),
            ScenarioTeardownReport::successful_for_test(),
        )
        .unwrap();
    accumulator.finish_scenario(&execution_id);
    accumulator.mark_run_finished();

    let report = accumulator.finish().unwrap();
    assert!(
        outcome(&report)
            .failures()
            .iter()
            .any(|failure| failure.category() == ScenarioFailureCategory::FixtureBinding)
    );
}

pub(super) fn clock() -> ClockControl {
    ClockControl::Fixed(FixedTimestep::parse("1/60").unwrap())
}

#[test]
fn stale_output_is_removed_and_replaced_by_fresh_failure_evidence() {
    let directory = unique_temp_directory();
    fs::create_dir(&directory).unwrap();
    let path = directory.join("evidence.ndjson");
    fs::write(&path, "stale passing evidence").unwrap();

    let output = EvidenceOutput::prepare(path.clone()).unwrap();
    assert!(!path.exists());
    let fresh = b"{\"record\":\"completion\",\"outcome\":\"failed\"}\n";
    output.publish(fresh).unwrap();
    assert_eq!(fs::read(&path).unwrap(), fresh);
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);

    fs::remove_file(path).unwrap();
    fs::remove_dir(directory).unwrap();
}

#[test]
fn missing_evidence_folders_are_created_before_publishing() {
    let directory = unique_temp_directory();
    let path = directory.join("nested").join("evidence.ndjson");

    let output = EvidenceOutput::prepare(path.clone()).unwrap();
    assert!(path.parent().unwrap().is_dir());
    let fresh = b"{\"record\":\"completion\",\"outcome\":\"passed\"}\n";
    output.publish(fresh).unwrap();
    assert_eq!(fs::read(&path).unwrap(), fresh);

    fs::remove_dir_all(directory).unwrap();
}

fn unique_temp_directory() -> PathBuf {
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "acacia-acceptance-evidence-{}-{sequence}",
        std::process::id()
    ))
}

mod runtime_metadata;
