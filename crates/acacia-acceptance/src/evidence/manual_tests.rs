use acacia_validation::{
    EvidenceDigest, OracleClass, OracleIndependence, RunIdentity, ValidationOutcome,
};

use super::{
    test_run_provenance, AutomatedEvidenceEnvelope, AutomatedRunSubject, EvidenceReport,
    ManualEvidenceSubmission,
};
use crate::{AcceptanceEnvironment, AutomationMode, ExecutionTarget};

use super::tests::completed_report;

fn manual_report(scenario_id: &str) -> EvidenceReport {
    let mut scenario = completed_report(
        scenario_id,
        ValidationOutcome::Passed,
        "human judgment passed",
    )
    .scenarios()[0]
        .clone();
    scenario.automation = AutomationMode::Manual;
    scenario.oracle_class = OracleClass::HumanReview;
    scenario.oracle_independence = OracleIndependence::IndependentHumanJudgment;
    EvidenceReport::new(
        ExecutionTarget::new(AutomationMode::Manual, AcceptanceEnvironment::Headless),
        vec![scenario],
    )
    .unwrap()
}

fn submission_with(
    reviewer: &str,
    procedure: &str,
    locator: &str,
    content: &[u8],
    digest: EvidenceDigest,
) -> Result<ManualEvidenceSubmission, String> {
    ManualEvidenceSubmission::new(
        manual_report("runtime-manual-001"),
        "repository-revision",
        reviewer,
        procedure,
        locator,
        "text/plain",
        content,
        digest,
        "manual-run",
        "independent reviewer",
        "headless",
        test_run_provenance(EvidenceDigest::from_bytes(b"manual test catalog")),
    )
}

fn valid_submission() -> ManualEvidenceSubmission {
    let content = b"reviewed runtime-manual-001 against the authored procedure";
    submission_with(
        "reviewer:alice",
        "inspect the isolated fixture and compare the observed state independently",
        "manual-review.txt",
        content,
        EvidenceDigest::from_bytes(content),
    )
    .unwrap()
}

#[test]
fn manual_submission_round_trips_with_run_report_and_artifact_binding() {
    let submission = valid_submission();
    assert_eq!(
        ManualEvidenceSubmission::parse(&submission.encode()).unwrap(),
        submission
    );
}

#[test]
fn generic_automated_envelope_rejects_manual_reports() {
    let report = manual_report("runtime-manual-001");
    let subject = AutomatedRunSubject::new(
        ExecutionTarget::new(AutomationMode::Manual, AcceptanceEnvironment::Headless),
        EvidenceDigest::from_bytes(b"runner"),
        EvidenceDigest::from_bytes(b"features"),
        EvidenceDigest::from_bytes(b"fixtures"),
        "revision",
    );
    let run = RunIdentity::new(
        "forged-manual-run",
        subject.digest(),
        "automated runner",
        "headless",
        test_run_provenance(EvidenceDigest::from_bytes(b"automated test catalog")),
    )
    .unwrap();
    assert!(AutomatedEvidenceEnvelope::new(report, run, subject)
        .unwrap_err()
        .contains("manual evidence cannot use"));
}

#[test]
fn manual_submission_requires_reviewer_procedure_and_nonempty_artifact() {
    let content = b"judgment";
    let digest = EvidenceDigest::from_bytes(content);
    assert!(
        submission_with("", "procedure", "artifact.txt", content, digest.clone())
            .unwrap_err()
            .contains("reviewer identity")
    );
    assert!(
        submission_with("   ", "procedure", "artifact.txt", content, digest.clone())
            .unwrap_err()
            .contains("reviewer identity")
    );
    assert!(
        submission_with("reviewer", "", "artifact.txt", content, digest.clone())
            .unwrap_err()
            .contains("procedure")
    );
    assert!(
        submission_with("reviewer", "procedure", "", content, digest)
            .unwrap_err()
            .contains("artifact locator")
    );
    assert!(submission_with(
        "reviewer",
        "procedure",
        "artifact.txt",
        b"",
        EvidenceDigest::from_bytes(b""),
    )
    .unwrap_err()
    .contains("content must not be empty"));
}

#[test]
fn manual_submission_rejects_artifact_digest_mismatch() {
    let error = submission_with(
        "reviewer",
        "procedure",
        "artifact.txt",
        b"judgment",
        EvidenceDigest::from_bytes(b"different"),
    )
    .unwrap_err();
    assert!(error.contains("digest does not match"));
}

#[test]
fn manual_submission_rejects_report_and_fixture_transplants() {
    let first = valid_submission().encode();
    let second_content = b"second judgment";
    let second = ManualEvidenceSubmission::new(
        manual_report("runtime-manual-002"),
        "repository-revision",
        "reviewer:bob",
        "a second independent procedure",
        "second-review.txt",
        "text/plain",
        second_content,
        EvidenceDigest::from_bytes(second_content),
        "manual-run-two",
        "independent reviewer",
        "headless",
        test_run_provenance(EvidenceDigest::from_bytes(b"manual test catalog")),
    )
    .unwrap()
    .encode();
    let first_report = first
        .lines()
        .find(|line| line.starts_with("report\t"))
        .unwrap();
    let second_report = second
        .lines()
        .find(|line| line.starts_with("report\t"))
        .unwrap();
    let report_transplant = first.replacen(first_report, second_report, 1);
    assert!(ManualEvidenceSubmission::parse(&report_transplant).is_err());

    let scenario_line = first
        .lines()
        .find(|line| line.starts_with("scenario\t"))
        .unwrap();
    let fields = scenario_line.split('\t').collect::<Vec<_>>();
    let fixture_transplant = first.replacen(
        scenario_line,
        &format!(
            "{}\t{}\t{}",
            fields[0],
            fields[1],
            EvidenceDigest::from_bytes(b"other fixture")
        ),
        1,
    );
    assert!(ManualEvidenceSubmission::parse(&fixture_transplant)
        .unwrap_err()
        .contains("scenario and fixture bindings"));
}

#[test]
fn manual_submission_binds_revision_reviewer_and_full_run_identity() {
    let encoded = valid_submission().encode();
    let changed_revision = encoded.replacen(
        "revision\trepository-revision",
        "revision\tother-revision",
        1,
    );
    assert!(ManualEvidenceSubmission::parse(&changed_revision)
        .unwrap_err()
        .contains("run identity is not bound"));

    let changed_reviewer =
        encoded.replacen("reviewer\treviewer%3Aalice", "reviewer\treviewer%3Abob", 1);
    assert!(ManualEvidenceSubmission::parse(&changed_reviewer)
        .unwrap_err()
        .contains("run identity is not bound"));

    let changed_invocation = encoded.replacen("\tmanual-run\t", "\tmanual-run-two\t", 1);
    assert!(ManualEvidenceSubmission::parse(&changed_invocation)
        .unwrap_err()
        .contains("run digest does not match"));
}

#[test]
fn automated_oracle_cannot_construct_manual_attestation() {
    let report = completed_report(
        "runtime-automated-001",
        ValidationOutcome::Passed,
        "automated",
    );
    let content = b"forged manual judgment";
    let error = ManualEvidenceSubmission::new(
        report,
        "revision",
        "reviewer",
        "procedure",
        "artifact.txt",
        "text/plain",
        content,
        EvidenceDigest::from_bytes(content),
        "manual-run",
        "reviewer",
        "manual",
        test_run_provenance(EvidenceDigest::from_bytes(b"manual test catalog")),
    )
    .unwrap_err();
    assert!(error.contains("manual report scope"));
}
