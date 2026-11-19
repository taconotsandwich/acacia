use std::{collections::BTreeSet, num::NonZeroUsize, path::PathBuf};

use acacia_validation::{EvidenceDefinitionId, EvidenceDigest, OracleId};

use super::{
    ArtifactLogicalPath, ArtifactMediaType, AutomatedEvidenceReport, AutomatedRunFailure,
    AutomatedScenarioEvidenceRecord, ObservationSetContract, ObservationValue, ScenarioArtifact,
    ScenarioArtifactId, ScenarioArtifactSet, ScenarioAuthorityRecord, ScenarioOutcome,
    ScenarioSkip, ScenarioStepKind, ScenarioStepPhase,
    model_tests::unavailable_gpu_execution_decision,
    outcome::{CompletedScenarioEvidence, ScenarioOutcomeEvidence},
    outcome_tests,
};
use crate::{
    AcceptanceEnvironment, CapabilityExecutionDecision, ExecutionTarget, FixtureFileIdentity,
    FixtureIdentity, FixtureSourceKind, GherkinScenarioId, ScenarioCapability, ScenarioMetadata,
    ScenarioReviewStatus,
    contract::{ScenarioEvidenceAuthority, ScenarioEvidencePolicy},
    fixture::fixture_content_digest,
};

const ARTIFACT_BYTES: &[u8] = b"\0record artifact\n\xff";

fn metadata(scenario_id: &str, environment: AcceptanceEnvironment) -> ScenarioMetadata {
    let mut metadata = outcome_tests::metadata();
    metadata.scenario_id = GherkinScenarioId::parse(scenario_id).unwrap();
    metadata.scenario = format!("Record boundary {scenario_id}");
    metadata.environment = environment;
    metadata
}

fn fixture() -> FixtureIdentity {
    let contents = b"[project]\nname = \"record-tests\"\n".to_vec();
    let files = vec![FixtureFileIdentity {
        relative_path: "acacia.toml".to_owned(),
        permission_mode: 0o644,
        byte_length: u64::try_from(contents.len()).unwrap(),
        content_digest: EvidenceDigest::from_bytes(&contents),
        contents,
    }];
    FixtureIdentity {
        name: "record-tests".to_owned(),
        source_kind: FixtureSourceKind::Local,
        source_path: PathBuf::from("/fixtures/record-tests"),
        content_digest: fixture_content_digest(&files),
        files,
    }
}

fn authority(
    metadata: &ScenarioMetadata,
    policy: &ScenarioEvidencePolicy,
    review_status: ScenarioReviewStatus,
) -> ScenarioEvidenceAuthority {
    ScenarioEvidenceAuthority::for_test(
        metadata.execution_ids().into_iter().next().unwrap(),
        metadata.clone(),
        policy.clone(),
        review_status,
    )
}

fn artifact_set() -> ScenarioArtifactSet {
    ScenarioArtifactSet::new(vec![ScenarioArtifact::from_bytes(
        ScenarioArtifactId::parse("record.payload").unwrap(),
        ArtifactLogicalPath::parse("records/payload.bin").unwrap(),
        ArtifactMediaType::parse("application/octet-stream").unwrap(),
        ARTIFACT_BYTES,
    )])
    .unwrap()
}

fn completed_outcome(
    authority: &ScenarioEvidenceAuthority,
    actual: Option<bool>,
    artifacts: ScenarioArtifactSet,
    skips: Vec<ScenarioSkip>,
) -> ScenarioOutcomeEvidence {
    let observations = actual.map_or_else(Vec::new, |actual| {
        vec![outcome_tests::typed_observation(authority.policy(), actual)]
    });
    let mut input = outcome_tests::completed(observations);
    input.capability_decision =
        CapabilityExecutionDecision::for_test(authority.execution_id().clone(), Vec::new());
    input.artifacts = artifacts;
    input.skips = skips;
    ScenarioOutcomeEvidence::completed(authority, CompletedScenarioEvidence::for_test(input))
        .unwrap()
}

fn passed_record(
    scenario_id: &str,
    environment: AcceptanceEnvironment,
    artifacts: ScenarioArtifactSet,
) -> AutomatedScenarioEvidenceRecord {
    let metadata = metadata(scenario_id, environment);
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let outcome = completed_outcome(&authority, Some(true), artifacts, Vec::new());
    AutomatedScenarioEvidenceRecord::from_runtime(&authority, Some(fixture()), outcome).unwrap()
}

fn failed_record(scenario_id: &str) -> AutomatedScenarioEvidenceRecord {
    let metadata = metadata(scenario_id, AcceptanceEnvironment::Headless);
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let outcome = completed_outcome(
        &authority,
        Some(false),
        ScenarioArtifactSet::default(),
        Vec::new(),
    );
    AutomatedScenarioEvidenceRecord::from_runtime(&authority, Some(fixture()), outcome).unwrap()
}

fn skipped_record(scenario_id: &str) -> AutomatedScenarioEvidenceRecord {
    let metadata = metadata(scenario_id, AcceptanceEnvironment::Headless);
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let skip = ScenarioSkip::runtime_step(
        ScenarioStepPhase::Scenario,
        ScenarioStepKind::Then,
        NonZeroUsize::new(7).unwrap(),
        "the record is observed",
        "a prior step prevented execution",
    )
    .unwrap();
    let outcome = completed_outcome(&authority, None, ScenarioArtifactSet::default(), vec![skip]);
    AutomatedScenarioEvidenceRecord::from_runtime(&authority, Some(fixture()), outcome).unwrap()
}

fn unavailable_record(scenario_id: &str) -> AutomatedScenarioEvidenceRecord {
    let mut metadata = metadata(scenario_id, AcceptanceEnvironment::Headless);
    metadata.capabilities.insert(ScenarioCapability::Gpu);
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let decision = unavailable_gpu_execution_decision(authority.execution_id().clone());
    let outcome = ScenarioOutcomeEvidence::capability_unavailable(&authority, &decision).unwrap();
    AutomatedScenarioEvidenceRecord::from_runtime(&authority, Some(fixture()), outcome).unwrap()
}

fn disputed_record(scenario_id: &str) -> AutomatedScenarioEvidenceRecord {
    let metadata = metadata(scenario_id, AcceptanceEnvironment::Headless);
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Disputed);
    let outcome = ScenarioOutcomeEvidence::disputed(&authority).unwrap();
    AutomatedScenarioEvidenceRecord::from_runtime(&authority, None, outcome).unwrap()
}

fn expected_ids(
    records: &[AutomatedScenarioEvidenceRecord],
) -> BTreeSet<crate::ScenarioExecutionId> {
    records
        .iter()
        .map(|record| record.execution_id().clone())
        .collect()
}

fn report(
    records: Vec<AutomatedScenarioEvidenceRecord>,
    run_failures: Vec<AutomatedRunFailure>,
) -> AutomatedEvidenceReport {
    let expected = expected_ids(&records);
    AutomatedEvidenceReport::new(
        ExecutionTarget::new(
            crate::AutomationMode::Automated,
            AcceptanceEnvironment::Headless,
        ),
        EvidenceDigest::from_bytes(b"record test catalog"),
        expected,
        records,
        run_failures,
    )
    .unwrap()
}

#[test]
fn authority_record_is_a_complete_immutable_authority_projection() {
    let metadata = metadata(
        "record-authority-projection-001",
        AcceptanceEnvironment::Headless,
    );
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);

    let record = ScenarioAuthorityRecord::from_authority(&authority);

    assert_eq!(record.execution_id(), authority.execution_id());
    assert_eq!(
        record.metadata().source_path.as_path(),
        authority.reviewed_source_path()
    );
    assert_eq!(record.evidence_id(), policy.evidence_id());
    assert_eq!(record.oracle_id(), policy.oracle_id());
    assert_eq!(
        record.oracle_observation_ids(),
        policy
            .oracle_observation_ids()
            .iter()
            .cloned()
            .collect::<Vec<_>>()
    );
    assert_eq!(record.policy_digest(), &policy.digest());
    assert_eq!(record.review_status(), ScenarioReviewStatus::Approved);
    assert_eq!(
        record.reviewed_source_digest(),
        authority.reviewed_source_digest()
    );
    assert_eq!(
        record.feature_corpus_digest(),
        authority.feature_corpus_digest()
    );
    assert_eq!(record.authority_digest(), authority.digest());
}

#[test]
fn scenario_record_rejects_foreign_execution_identity_and_authority_digest() {
    let policy = outcome_tests::policy();
    let expected_metadata = metadata(
        "record-binding-expected-001",
        AcceptanceEnvironment::Headless,
    );
    let expected_authority = authority(&expected_metadata, &policy, ScenarioReviewStatus::Approved);
    let foreign_metadata = metadata(
        "record-binding-foreign-001",
        AcceptanceEnvironment::Headless,
    );
    let foreign_authority = authority(&foreign_metadata, &policy, ScenarioReviewStatus::Approved);
    let foreign_outcome = completed_outcome(
        &foreign_authority,
        Some(true),
        ScenarioArtifactSet::default(),
        Vec::new(),
    );

    let identity_error = AutomatedScenarioEvidenceRecord::from_runtime(
        &expected_authority,
        Some(fixture()),
        foreign_outcome,
    )
    .unwrap_err();
    assert!(identity_error.contains("does not match authority"));

    let changed_policy = ScenarioEvidencePolicy::new(
        EvidenceDefinitionId::parse("acceptance.record-changed").unwrap(),
        OracleId::parse("oracle.outcome-evidence").unwrap(),
        vec![outcome_tests::observation_id()],
        ObservationSetContract::new(vec![outcome_tests::observation_contract(true)]).unwrap(),
        Vec::new(),
    )
    .unwrap();
    let changed_authority = authority(
        &expected_metadata,
        &changed_policy,
        ScenarioReviewStatus::Approved,
    );
    let changed_outcome = completed_outcome(
        &changed_authority,
        Some(true),
        ScenarioArtifactSet::default(),
        Vec::new(),
    );

    let digest_error = AutomatedScenarioEvidenceRecord::from_runtime(
        &expected_authority,
        Some(fixture()),
        changed_outcome,
    )
    .unwrap_err();
    assert!(digest_error.contains("authority digest does not match"));
}

#[test]
fn approved_record_preserves_a_programmatically_constructed_input() {
    let metadata = metadata(
        "record-missing-fixture-001",
        AcceptanceEnvironment::Headless,
    );
    let policy = outcome_tests::policy();
    let authority = authority(&metadata, &policy, ScenarioReviewStatus::Approved);
    let outcome = completed_outcome(
        &authority,
        Some(true),
        ScenarioArtifactSet::default(),
        Vec::new(),
    );

    let record = AutomatedScenarioEvidenceRecord::from_runtime(&authority, None, outcome).unwrap();
    assert!(record.fixture().is_none());
    assert_eq!(record.outcome(), ScenarioOutcome::Passed);
}

#[test]
fn scenario_record_preserves_raw_and_typed_observations_and_artifact_bytes() {
    let record = passed_record(
        "record-payload-preservation-001",
        AcceptanceEnvironment::Headless,
        artifact_set(),
    );
    let outcome = record.outcome_record();

    assert_eq!(outcome.outcome(), ScenarioOutcome::Passed);
    assert_eq!(outcome.raw_observations().len(), 1);
    assert_eq!(
        outcome.raw_observations()[0].value(),
        &ObservationValue::Bool(true)
    );
    assert_eq!(outcome.observations().len(), 1);
    assert_eq!(
        outcome.observations()[0].actual(),
        &ObservationValue::Bool(true)
    );
    let artifact_id = ScenarioArtifactId::parse("record.payload").unwrap();
    let artifact = outcome.artifacts().get(&artifact_id).unwrap();
    assert_eq!(artifact.bytes(), ARTIFACT_BYTES);
    assert_eq!(
        artifact.byte_len(),
        u64::try_from(ARTIFACT_BYTES.len()).unwrap()
    );
    assert_eq!(
        artifact.digest(),
        &EvidenceDigest::from_bytes(ARTIFACT_BYTES)
    );
}

#[test]
fn report_requires_the_exact_full_target_inventory() {
    let first = passed_record(
        "record-inventory-first-001",
        AcceptanceEnvironment::Headless,
        ScenarioArtifactSet::default(),
    );
    let second = skipped_record("record-inventory-second-001");
    let expected = expected_ids(&[first.clone(), second.clone()]);
    let target = ExecutionTarget::new(
        crate::AutomationMode::Automated,
        AcceptanceEnvironment::Headless,
    );
    let digest = EvidenceDigest::from_bytes(b"record inventory catalog");

    let missing = AutomatedEvidenceReport::new(
        target,
        digest.clone(),
        expected.clone(),
        vec![first.clone()],
        Vec::new(),
    )
    .unwrap_err();
    assert!(missing.contains("does not exactly match"));
    assert!(missing.contains("record-inventory-second-001"));

    let unexpected = AutomatedEvidenceReport::new(
        target,
        digest.clone(),
        BTreeSet::from([first.execution_id().clone()]),
        vec![first.clone(), second],
        Vec::new(),
    )
    .unwrap_err();
    assert!(unexpected.contains("does not exactly match"));
    assert!(unexpected.contains("record-inventory-second-001"));

    let duplicate = AutomatedEvidenceReport::new(
        target,
        digest.clone(),
        BTreeSet::from([first.execution_id().clone()]),
        vec![first.clone(), first],
        Vec::new(),
    )
    .unwrap_err();
    assert!(duplicate.contains("duplicate scenario evidence"));

    let outside = passed_record(
        "record-inventory-editor-001",
        AcceptanceEnvironment::Editor,
        ScenarioArtifactSet::default(),
    );
    let outside_error = AutomatedEvidenceReport::new(
        target,
        digest,
        BTreeSet::from([outside.execution_id().clone()]),
        vec![outside],
        Vec::new(),
    )
    .unwrap_err();
    assert!(outside_error.contains("outside report target"));
}

#[test]
fn report_orders_records_and_failures_and_counts_all_five_terminal_states() {
    let records = vec![
        skipped_record("record-state-skipped-001"),
        disputed_record("record-state-disputed-001"),
        passed_record(
            "record-state-passed-001",
            AcceptanceEnvironment::Headless,
            ScenarioArtifactSet::default(),
        ),
        unavailable_record("record-state-unavailable-001"),
        failed_record("record-state-failed-001"),
    ];
    let failures = vec![
        AutomatedRunFailure::new("run.zeta", "second diagnostic").unwrap(),
        AutomatedRunFailure::new("run.alpha", "first diagnostic").unwrap(),
    ];

    let report = report(records, failures);

    let ids = report
        .scenarios()
        .iter()
        .map(|record| record.execution_id().to_string())
        .collect::<Vec<_>>();
    let mut sorted_ids = ids.clone();
    sorted_ids.sort();
    assert_eq!(ids, sorted_ids);
    assert_eq!(
        report
            .run_failures()
            .iter()
            .map(|failure| (failure.code().as_str(), failure.diagnostic()))
            .collect::<Vec<_>>(),
        vec![
            ("run.alpha", "first diagnostic"),
            ("run.zeta", "second diagnostic"),
        ]
    );
    let summary = report.summary();
    assert_eq!(summary.selected(), 5);
    assert_eq!(summary.passed(), 1);
    assert_eq!(summary.failed(), 1);
    assert_eq!(summary.unavailable(), 1);
    assert_eq!(summary.skipped(), 1);
    assert_eq!(summary.disputed(), 1);
    assert!(!report.is_success());
}

#[test]
fn failure_lines_say_why_each_unpassed_scenario_and_the_run_failed() {
    let report = report(
        vec![
            passed_record(
                "record-lines-passed-001",
                AcceptanceEnvironment::Headless,
                ScenarioArtifactSet::default(),
            ),
            failed_record("record-lines-failed-001"),
            disputed_record("record-lines-disputed-001"),
        ],
        vec![AutomatedRunFailure::new("run.fixture-drift", "fixture sources changed").unwrap()],
    );

    let lines = report.failure_lines();

    assert_eq!(lines.len(), 3, "{lines:#?}");
    assert_eq!(
        lines[0],
        "run failure `run.fixture-drift`: fixture sources changed"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("record-lines-failed-001")
                && line.contains(" failed: observation `")
                && line.contains("did not match its reviewed contract; actual Bool(false)")),
        "{lines:#?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.contains("record-lines-disputed-001") && line.ends_with(" disputed")),
        "{lines:#?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.contains("record-lines-passed-001")),
        "{lines:#?}"
    );
}

#[test]
fn an_exact_all_disputed_inventory_is_complete_but_red() {
    let report = report(vec![disputed_record("record-all-disputed-001")], Vec::new());

    assert_eq!(report.summary().selected(), 1);
    assert_eq!(report.summary().disputed(), 1);
    assert!(!report.is_success());
}

#[test]
fn a_post_collection_run_failure_turns_a_green_report_red_and_stays_canonical() {
    let mut report = report(
        vec![passed_record(
            "record-post-collection-failure-001",
            AcceptanceEnvironment::Headless,
            ScenarioArtifactSet::default(),
        )],
        Vec::new(),
    );
    assert!(report.is_success());

    report
        .record_run_failure(
            "fixture.inventory.changed",
            "fixture bytes changed after execution",
        )
        .unwrap();
    report
        .record_run_failure("artifact.publication.delayed", "publication was delayed")
        .unwrap();

    assert!(!report.is_success());
    assert_eq!(
        report
            .run_failures()
            .iter()
            .map(|failure| (failure.code().as_str(), failure.diagnostic()))
            .collect::<Vec<_>>(),
        vec![
            ("artifact.publication.delayed", "publication was delayed"),
            (
                "fixture.inventory.changed",
                "fixture bytes changed after execution"
            ),
        ]
    );
    let duplicate = report
        .record_run_failure(
            "fixture.inventory.changed",
            "fixture bytes changed after execution",
        )
        .unwrap_err();
    assert!(duplicate.contains("repeats run failure"));
}
