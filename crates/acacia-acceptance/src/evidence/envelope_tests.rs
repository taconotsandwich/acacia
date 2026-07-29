use acacia_validation::{EvidenceDigest, RunIdentity, ValidationOutcome};

use super::{test_run_provenance, AutomatedEvidenceEnvelope, AutomatedRunSubject};
use crate::AcceptanceEnvironment;

use super::tests::{completed_report, target};

fn envelope(invocation: &str) -> AutomatedEvidenceEnvelope {
    let subject = AutomatedRunSubject::new(
        target(AcceptanceEnvironment::Headless),
        EvidenceDigest::from_bytes(b"runner"),
        EvidenceDigest::from_bytes(b"features"),
        EvidenceDigest::from_bytes(b"fixtures"),
        "repository-revision",
    );
    let run = RunIdentity::new(
        invocation,
        subject.digest(),
        "acceptance runner",
        "headless",
        test_run_provenance(EvidenceDigest::from_bytes(b"acceptance test catalog")),
    )
    .unwrap();
    AutomatedEvidenceEnvelope::new(
        completed_report(
            "runtime-envelope-001",
            ValidationOutcome::Passed,
            "completed",
        ),
        run,
        subject,
    )
    .unwrap()
}

#[test]
fn automated_envelope_round_trips_canonically() {
    let envelope = envelope("run-one");
    assert_eq!(
        AutomatedEvidenceEnvelope::parse(&envelope.encode()).unwrap(),
        envelope
    );
}

#[test]
fn automated_envelope_rejects_same_report_transplanted_to_another_run() {
    let first = envelope("run-one").encode();
    let second = envelope("run-two").encode();
    let first_run = first
        .lines()
        .find(|line| line.starts_with("run\t"))
        .unwrap();
    let second_run = second
        .lines()
        .find(|line| line.starts_with("run\t"))
        .unwrap();
    let replay = first.replacen(first_run, second_run, 1);
    let error = AutomatedEvidenceEnvelope::parse(&replay)
        .expect_err("one report cannot be replayed under a different run identity");
    assert!(error.contains("binding does not match"));
}

#[test]
fn automated_envelope_binds_repository_revision_into_the_run_subject() {
    let encoded = envelope("run-one").encode();
    let changed_revision = encoded.replacen("repository-revision", "other-revision", 1);
    let error = AutomatedEvidenceEnvelope::parse(&changed_revision)
        .expect_err("a revision relabel must invalidate the run subject");
    assert!(error.contains("run subject digest does not match"));
}

#[test]
fn automated_envelope_rejects_report_and_numeric_mutations() {
    let encoded = envelope("run-one").encode();
    let changed_report = encoded.replacen("636F6D706C65746564", "666F72676564202020", 1);
    assert!(AutomatedEvidenceEnvelope::parse(&changed_report)
        .unwrap_err()
        .contains("report digest does not match"));

    let report_line = encoded
        .lines()
        .find(|line| line.starts_with("report\t"))
        .unwrap();
    let fields = report_line.split('\t').collect::<Vec<_>>();
    let leading_length = encoded.replacen(
        report_line,
        &format!(
            "{}\t{}\t0{}\t{}",
            fields[0], fields[1], fields[2], fields[3]
        ),
        1,
    );
    assert!(AutomatedEvidenceEnvelope::parse(&leading_length)
        .unwrap_err()
        .contains("canonical byte encoding"));
}
