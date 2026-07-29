use std::collections::BTreeMap;

use acacia_validation::{EvidenceDigest, ValidationOutcome};

use super::{
    AcceptanceAggregateQualification, AcceptanceEvidenceSubmission, AcceptanceQualificationError,
};
use crate::{ExecutionClass, FixtureIdentity, ManualEvidenceSubmission, ScenarioMetadata};

use super::test_support::{
    envelope, fixtures, report, reviewed_corpus, run_provenance, scenario, scenario_evidence,
    TempRepository, TEST_REVISION,
};

fn qualify_acceptance_reports(
    repository: &TempRepository,
    _metadata: &[ScenarioMetadata],
    fixtures: &BTreeMap<String, FixtureIdentity>,
    submissions: Vec<AcceptanceEvidenceSubmission>,
    manual_submissions: Vec<ManualEvidenceSubmission>,
    repository_revision: &str,
) -> Result<AcceptanceAggregateQualification, AcceptanceQualificationError> {
    let reviewed = reviewed_corpus(repository);
    super::aggregate::qualify_acceptance_reports(
        &reviewed,
        fixtures,
        submissions,
        manual_submissions,
        repository_revision,
    )
}

fn submission(
    repository: &TempRepository,
    resolved: &BTreeMap<String, FixtureIdentity>,
    metadata: &ScenarioMetadata,
    invocation: &str,
) -> AcceptanceEvidenceSubmission {
    AcceptanceEvidenceSubmission {
        envelope: envelope(
            repository,
            std::slice::from_ref(metadata),
            resolved,
            report(vec![scenario_evidence(metadata)]),
            invocation,
        ),
        evidence_locator: format!("evidence-{}.tsv", metadata.execution_class),
    }
}

pub(super) fn manual_submission(
    repository: &TempRepository,
    metadata: &ScenarioMetadata,
    invocation: &str,
) -> ManualEvidenceSubmission {
    let content = format!(
        "reviewer observed scenario {} using the independent procedure",
        metadata.scenario_id
    );
    ManualEvidenceSubmission::new(
        report(vec![scenario_evidence(metadata)]),
        TEST_REVISION,
        "reviewer:acceptance-test",
        "inspect the isolated fixture and judge the authored behavior independently",
        "manual-review.txt",
        "text/plain",
        content.as_bytes(),
        EvidenceDigest::from_bytes(content.as_bytes()),
        invocation,
        "independent acceptance reviewer",
        metadata.environment.as_str(),
        run_provenance(
            repository,
            std::slice::from_ref(metadata),
            ExecutionClass::Manual,
        ),
    )
    .unwrap()
}

#[test]
fn aggregate_requires_every_authored_automated_and_manual_class() {
    let repository = TempRepository::new();
    let deterministic = scenario(
        &repository,
        "aggregate-deterministic-001",
        ExecutionClass::Deterministic,
    );
    let gpu = scenario(&repository, "aggregate-gpu-001", ExecutionClass::Gpu);
    let manual = scenario(&repository, "aggregate-manual-001", ExecutionClass::Manual);
    let metadata = vec![deterministic.clone(), gpu, manual];
    let resolved = fixtures(&metadata);

    let aggregate = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        vec![submission(
            &repository,
            &resolved,
            &deterministic,
            "deterministic-run",
        )],
        Vec::new(),
        TEST_REVISION,
    )
    .unwrap();

    assert_eq!(aggregate.executions().len(), 3);
    assert_eq!(aggregate.executions()[0].outcome, ValidationOutcome::Passed);
    assert_eq!(
        aggregate
            .executions()
            .iter()
            .find(|execution| execution.execution_class == ExecutionClass::Gpu)
            .unwrap()
            .outcome,
        ValidationOutcome::NotRun
    );
    assert_eq!(
        aggregate
            .executions()
            .iter()
            .find(|execution| execution.execution_class == ExecutionClass::Manual)
            .unwrap()
            .outcome,
        ValidationOutcome::ManualRequired
    );
    assert_eq!(aggregate.outcome(), ValidationOutcome::ManualRequired);
    assert!(!aggregate.qualifies_scope());
}

#[test]
fn aggregate_qualifies_only_with_distinct_evidence_for_all_four_classes() {
    let repository = TempRepository::new();
    let metadata = vec![
        scenario(
            &repository,
            "aggregate-deterministic-001",
            ExecutionClass::Deterministic,
        ),
        scenario(&repository, "aggregate-gpu-001", ExecutionClass::Gpu),
        scenario(
            &repository,
            "aggregate-wallclock-001",
            ExecutionClass::Wallclock,
        ),
        scenario(&repository, "aggregate-manual-001", ExecutionClass::Manual),
    ];
    let resolved = fixtures(&metadata);
    let submissions = metadata
        .iter()
        .filter(|scenario| scenario.execution_class.is_automated())
        .enumerate()
        .map(|(index, metadata)| {
            submission(
                &repository,
                &resolved,
                metadata,
                &format!("automated-run-{index}"),
            )
        })
        .collect();
    let manual = manual_submission(
        &repository,
        metadata
            .iter()
            .find(|scenario| scenario.execution_class == ExecutionClass::Manual)
            .unwrap(),
        "manual-run",
    );

    let aggregate = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        submissions,
        vec![manual],
        TEST_REVISION,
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
fn aggregate_preserves_the_single_complete_deterministic_gate() {
    let repository = TempRepository::new();
    let deterministic = scenario(
        &repository,
        "aggregate-deterministic-001",
        ExecutionClass::Deterministic,
    );
    let metadata = vec![deterministic.clone()];
    let resolved = fixtures(&metadata);

    let aggregate = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        vec![submission(
            &repository,
            &resolved,
            &deterministic,
            "deterministic-only-run",
        )],
        Vec::new(),
        TEST_REVISION,
    )
    .unwrap();

    assert_eq!(aggregate.outcome(), ValidationOutcome::Passed);
    assert!(aggregate.qualifies_scope());
}

#[test]
fn aggregate_rejects_unauthored_duplicate_and_replayed_submissions() {
    let repository = TempRepository::new();
    let deterministic = scenario(
        &repository,
        "aggregate-deterministic-001",
        ExecutionClass::Deterministic,
    );
    let gpu = scenario(&repository, "aggregate-gpu-001", ExecutionClass::Gpu);
    let metadata = vec![deterministic.clone(), gpu];
    let resolved = fixtures(&metadata);

    let mut unauthored_evidence = scenario_evidence(&deterministic);
    unauthored_evidence.execution_class = ExecutionClass::Wallclock;
    let unauthored = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        vec![AcceptanceEvidenceSubmission {
            envelope: envelope(
                &repository,
                &metadata,
                &resolved,
                report(vec![unauthored_evidence]),
                "unauthored-run",
            ),
            evidence_locator: "wallclock.tsv".to_owned(),
        }],
        Vec::new(),
        TEST_REVISION,
    )
    .unwrap_err();
    assert!(matches!(
        unauthored,
        AcceptanceQualificationError::InvalidInput(ref message)
            if message.contains("unauthored execution class")
    ));

    let duplicate_class = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        vec![
            submission(
                &repository,
                &resolved,
                &deterministic,
                "deterministic-run-one",
            ),
            submission(
                &repository,
                &resolved,
                &deterministic,
                "deterministic-run-two",
            ),
        ],
        Vec::new(),
        TEST_REVISION,
    )
    .unwrap_err();
    assert!(matches!(
        duplicate_class,
        AcceptanceQualificationError::InvalidInput(ref message)
            if message.contains("duplicate acceptance evidence")
    ));

    let replay = submission(&repository, &resolved, &deterministic, "replayed-run");
    let replayed = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        vec![
            AcceptanceEvidenceSubmission {
                envelope: replay.envelope.clone(),
                evidence_locator: replay.evidence_locator.clone(),
            },
            replay,
        ],
        Vec::new(),
        TEST_REVISION,
    )
    .unwrap_err();
    assert!(matches!(
        replayed,
        AcceptanceQualificationError::InvalidInput(ref message)
            if message.contains("reuse run identity")
    ));
}

#[test]
fn aggregate_rejects_duplicate_or_unauthored_manual_attestations() {
    let repository = TempRepository::new();
    let manual = scenario(&repository, "aggregate-manual-001", ExecutionClass::Manual);
    let metadata = vec![manual.clone()];
    let resolved = fixtures(&metadata);

    let duplicate = qualify_acceptance_reports(
        &repository,
        &metadata,
        &resolved,
        Vec::new(),
        vec![
            manual_submission(&repository, &manual, "manual-run-one"),
            manual_submission(&repository, &manual, "manual-run-two"),
        ],
        TEST_REVISION,
    )
    .unwrap_err();
    assert!(matches!(
        duplicate,
        AcceptanceQualificationError::InvalidInput(ref message)
            if message.contains("duplicate manual reviewer attestations")
    ));

    let automated_repository = TempRepository::new();
    let automated = scenario(
        &automated_repository,
        "aggregate-automated-001",
        ExecutionClass::Deterministic,
    );
    let automated_metadata = vec![automated.clone()];
    let automated_resolved = fixtures(&automated_metadata);
    let unauthored = qualify_acceptance_reports(
        &automated_repository,
        &automated_metadata,
        &automated_resolved,
        vec![submission(
            &automated_repository,
            &automated_resolved,
            &automated,
            "automated-run",
        )],
        vec![manual_submission(
            &repository,
            &manual,
            "unauthored-manual-run",
        )],
        TEST_REVISION,
    )
    .unwrap_err();
    assert!(matches!(
        unauthored,
        AcceptanceQualificationError::InvalidInput(ref message)
            if message.contains("manual evidence was submitted for an unauthored execution class")
    ));
}
