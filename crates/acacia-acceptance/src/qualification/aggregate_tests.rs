use std::collections::BTreeMap;

use acacia_validation::{EvidenceDigest, ValidationOutcome};

use super::{
    AcceptanceAggregateQualification, AcceptanceEvidenceSubmission, AcceptanceQualificationError,
};
use crate::{
    contract::TestAuthorityScenario, AcceptanceEnvironment, FixtureIdentity,
    ManualEvidenceSubmission, ManualJudgment, ManualScenarioJudgment, ScenarioMetadata,
};

use super::test_support::{
    automated, envelope, exact_run_provenance, fixtures, manual, reviewed_corpus, scenario,
    TempRepository, TEST_REVISION,
};

fn qualify_acceptance_reports(
    repository: &TempRepository,
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submissions: Vec<AcceptanceEvidenceSubmission>,
    manual_submissions: Vec<ManualEvidenceSubmission>,
) -> Result<AcceptanceAggregateQualification, AcceptanceQualificationError> {
    super::aggregate::qualify_acceptance_reports(
        &reviewed_corpus(repository),
        fixtures,
        submissions,
        manual_submissions,
        TEST_REVISION,
    )
}

fn submission(
    repository: &TempRepository,
    resolved: &BTreeMap<String, FixtureIdentity>,
    metadata: &ScenarioMetadata,
    invocation: &str,
) -> AcceptanceEvidenceSubmission {
    let evidence = envelope(
        repository,
        resolved,
        crate::ExecutionTarget::from_metadata(metadata),
        invocation,
    );
    AcceptanceEvidenceSubmission {
        envelope: evidence.envelope,
        authority: evidence.authority,
        evidence_locator: format!(
            "evidence-{}-{}.ndjson",
            metadata.automation, metadata.environment
        ),
    }
}

pub(super) fn manual_submission(
    repository: &TempRepository,
    metadata: &ScenarioMetadata,
    invocation: &str,
) -> ManualEvidenceSubmission {
    manual_submission_with_judgment(repository, metadata, invocation, ManualJudgment::Conforms)
}

fn manual_submission_with_judgment(
    repository: &TempRepository,
    metadata: &ScenarioMetadata,
    invocation: &str,
    judgment: ManualJudgment,
) -> ManualEvidenceSubmission {
    let reviewed = reviewed_corpus(repository);
    let resolved = fixtures(reviewed.metadata());
    let target = manual(metadata.environment);
    let judgments = reviewed
        .metadata()
        .iter()
        .filter(|candidate| target.matches(candidate))
        .flat_map(ScenarioMetadata::execution_ids)
        .map(|execution_id| ManualScenarioJudgment::new(execution_id, judgment))
        .collect::<Vec<_>>();
    let content = format!(
        "reviewer observed scenario {} using the independent procedure",
        metadata.scenario_id
    );
    let artifact_digest = EvidenceDigest::from_bytes(content.as_bytes());
    let payload_digest = ManualEvidenceSubmission::canonical_payload_digest(
        &reviewed,
        &resolved,
        target,
        &judgments,
        TEST_REVISION,
        "reviewer:acceptance-test",
        "inspect the isolated fixture and judge the authored behavior independently",
        "manual-review.txt",
        "text/plain",
        content.as_bytes(),
        &artifact_digest,
    )
    .unwrap();
    let formal_catalog =
        super::acceptance_catalog_digest(&reviewed, TEST_REVISION, target).unwrap();
    let fixture_digest = crate::fixture_inventory_digest(&resolved).unwrap();
    ManualEvidenceSubmission::new(
        &reviewed,
        &resolved,
        target,
        judgments,
        TEST_REVISION,
        "reviewer:acceptance-test",
        "inspect the isolated fixture and judge the authored behavior independently",
        "manual-review.txt",
        "text/plain",
        content.as_bytes(),
        artifact_digest,
        invocation,
        "independent acceptance reviewer",
        metadata.environment.as_str(),
        exact_run_provenance(formal_catalog, fixture_digest, payload_digest),
    )
    .unwrap()
}

#[test]
fn aggregate_reports_missing_automated_and_manual_targets_without_fake_passes() {
    let repository = TempRepository::new();
    let headless = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let gpu = scenario(&repository, TestAuthorityScenario::Gpu);
    let manual_scenario = scenario(&repository, TestAuthorityScenario::ManualHeadless);
    let metadata = vec![headless.clone(), gpu, manual_scenario];
    let resolved = fixtures(&metadata);

    let aggregate = qualify_acceptance_reports(
        &repository,
        &resolved,
        vec![submission(
            &repository,
            &resolved,
            &headless,
            "headless-run",
        )],
        Vec::new(),
    )
    .unwrap();

    assert_eq!(aggregate.executions().len(), 3);
    assert_eq!(
        aggregate
            .executions()
            .iter()
            .find(|execution| execution.target == automated(AcceptanceEnvironment::Gpu))
            .unwrap()
            .outcome,
        ValidationOutcome::NotRun
    );
    assert_eq!(
        aggregate
            .executions()
            .iter()
            .find(|execution| execution.target == manual(AcceptanceEnvironment::Headless))
            .unwrap()
            .outcome,
        ValidationOutcome::ManualRequired
    );
    assert_eq!(aggregate.outcome(), ValidationOutcome::ManualRequired);
}

#[test]
fn aggregate_qualifies_with_distinct_evidence_for_every_authored_target() {
    let repository = TempRepository::new();
    let headless = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let gpu = scenario(&repository, TestAuthorityScenario::Gpu);
    let manual_scenario = scenario(&repository, TestAuthorityScenario::ManualEditor);
    let metadata = vec![headless.clone(), gpu.clone(), manual_scenario.clone()];
    let resolved = fixtures(&metadata);
    let aggregate = qualify_acceptance_reports(
        &repository,
        &resolved,
        vec![
            submission(&repository, &resolved, &headless, "headless-run"),
            submission(&repository, &resolved, &gpu, "gpu-run"),
        ],
        vec![manual_submission(
            &repository,
            &manual_scenario,
            "manual-run",
        )],
    )
    .unwrap();

    assert_eq!(aggregate.outcome(), ValidationOutcome::Passed);
    assert!(aggregate.qualifies_scope());
    assert!(aggregate
        .executions()
        .iter()
        .all(|execution| execution.qualification.is_some()));
}

#[test]
fn canonical_manual_submission_qualifies_exact_envelope_bytes() {
    let repository = TempRepository::new();
    let metadata = scenario(&repository, TestAuthorityScenario::ManualHeadless);
    let reviewed = reviewed_corpus(&repository);
    let resolved = fixtures(reviewed.metadata());
    let submission = manual_submission(&repository, &metadata, "manual-canonical-run");

    let qualification =
        super::qualify_manual_evidence(&reviewed, &resolved, &submission, TEST_REVISION).unwrap();

    assert_eq!(qualification.outcome(), ValidationOutcome::Passed);
    assert!(qualification.qualifies_scope());
    assert!(qualification.evidence.mappings().iter().all(|mapping| {
        mapping.artifact().media_type() == crate::MANUAL_EVIDENCE_MEDIA_TYPE
            && mapping.artifact().content() == submission.as_bytes()
    }));
}

#[test]
fn manual_nonconformance_is_honestly_red() {
    let repository = TempRepository::new();
    let metadata = scenario(&repository, TestAuthorityScenario::ManualHeadless);
    let reviewed = reviewed_corpus(&repository);
    let resolved = fixtures(reviewed.metadata());
    let submission = manual_submission_with_judgment(
        &repository,
        &metadata,
        "manual-nonconformance-run",
        ManualJudgment::DoesNotConform,
    );

    let qualification =
        super::qualify_manual_evidence(&reviewed, &resolved, &submission, TEST_REVISION).unwrap();

    assert_eq!(qualification.outcome(), ValidationOutcome::Failed);
    assert!(!qualification.qualifies_scope());
}

#[test]
fn aggregate_preserves_single_complete_automated_target_gate() {
    let repository = TempRepository::new();
    let headless = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let metadata = vec![headless.clone()];
    let resolved = fixtures(&metadata);
    let aggregate = qualify_acceptance_reports(
        &repository,
        &resolved,
        vec![submission(
            &repository,
            &resolved,
            &headless,
            "headless-only-run",
        )],
        Vec::new(),
    )
    .unwrap();
    assert_eq!(aggregate.outcome(), ValidationOutcome::Passed);
    assert!(aggregate.qualifies_scope());
}

#[test]
fn aggregate_rejects_unauthored_duplicate_and_replayed_submissions() {
    let repository = TempRepository::new();
    let headless = scenario(&repository, TestAuthorityScenario::HeadlessA);
    let metadata = vec![headless.clone()];
    let resolved = fixtures(&metadata);

    let foreign_repository = TempRepository::new();
    let foreign_gpu = scenario(&foreign_repository, TestAuthorityScenario::Gpu);
    let foreign_fixtures = fixtures(std::slice::from_ref(&foreign_gpu));
    let unauthored = submission(
        &foreign_repository,
        &foreign_fixtures,
        &foreign_gpu,
        "unauthored-run",
    );
    assert!(matches!(
        qualify_acceptance_reports(&repository, &resolved, vec![unauthored], Vec::new()),
        Err(AcceptanceQualificationError::InvalidInput(message))
            if message.contains("unauthored execution target")
    ));

    let duplicate = vec![
        submission(&repository, &resolved, &headless, "headless-run-one"),
        submission(&repository, &resolved, &headless, "headless-run-two"),
    ];
    assert!(matches!(
        qualify_acceptance_reports(&repository, &resolved, duplicate, Vec::new()),
        Err(AcceptanceQualificationError::InvalidInput(message))
            if message.contains("duplicate acceptance evidence")
    ));

    let replay = submission(&repository, &resolved, &headless, "replayed-run");
    let replayed = vec![
        AcceptanceEvidenceSubmission {
            envelope: replay.envelope.clone(),
            authority: replay.authority.clone(),
            evidence_locator: replay.evidence_locator.clone(),
        },
        replay,
    ];
    assert!(matches!(
        qualify_acceptance_reports(&repository, &resolved, replayed, Vec::new()),
        Err(AcceptanceQualificationError::InvalidInput(message))
            if message.contains("reuse run identity")
    ));
}

#[test]
fn aggregate_rejects_duplicate_manual_target_attestations() {
    let repository = TempRepository::new();
    let manual_scenario = scenario(&repository, TestAuthorityScenario::ManualHeadless);
    let metadata = vec![manual_scenario.clone()];
    let resolved = fixtures(&metadata);
    let submissions = vec![
        manual_submission(&repository, &manual_scenario, "manual-run-one"),
        manual_submission(&repository, &manual_scenario, "manual-run-two"),
    ];
    assert!(matches!(
        qualify_acceptance_reports(&repository, &resolved, Vec::new(), submissions),
        Err(AcceptanceQualificationError::InvalidInput(message))
            if message.contains("duplicate manual reviewer attestations")
    ));
}

#[test]
fn aggregate_rejects_unauthored_manual_attestations() {
    let manual_repository = TempRepository::new();
    let manual_scenario = scenario(&manual_repository, TestAuthorityScenario::ManualHeadless);
    let unauthored_manual = manual_submission(
        &manual_repository,
        &manual_scenario,
        "unauthored-manual-run",
    );

    let automated_repository = TempRepository::new();
    let automated = scenario(&automated_repository, TestAuthorityScenario::HeadlessA);
    let metadata = vec![automated.clone()];
    let resolved = fixtures(&metadata);
    assert!(matches!(
        qualify_acceptance_reports(
            &automated_repository,
            &resolved,
            vec![submission(
                &automated_repository,
                &resolved,
                &automated,
                "automated-run",
            )],
            vec![unauthored_manual],
        ),
        Err(AcceptanceQualificationError::InvalidInput(message))
            if message.contains("manual evidence was submitted for an unauthored execution target")
    ));
}
