use acacia_validation::EvidenceDigest;

use super::{
    CanonicalWireDocument, SCHEMA_ID, WireCompletion, WireOutcomeCounts, WireRecord,
    WireRunFailure, WireSubject, binding_digest,
};
use crate::evidence::format::wire::scalar::{WireAutomationMode, WireEnvironment, WireTarget};

fn counts() -> WireOutcomeCounts {
    WireOutcomeCounts {
        selected: 5,
        passed: 1,
        failed: 1,
        unavailable: 1,
        skipped: 1,
        disputed: 1,
    }
}

fn subject(revision: &str) -> WireSubject {
    let digest = EvidenceDigest::from_bytes(b"test");
    let mut subject = WireSubject {
        target: WireTarget {
            automation: WireAutomationMode::Automated,
            environment: WireEnvironment::Headless,
            platform_target: None,
        },
        closed_catalog_digest: digest.clone(),
        executable_digest: digest.clone(),
        feature_corpus_digest: digest.clone(),
        fixture_inventory_digest: digest.clone(),
        repository_revision: revision.to_owned(),
        subject_digest: digest,
    };
    subject.subject_digest = subject.expected_digest();
    subject
}

#[test]
fn outcome_counts_cover_all_five_terminal_states_exactly() {
    assert!(counts().validate().is_ok());

    let mut missing = counts();
    missing.disputed = 0;
    assert!(missing.validate().is_err());
}

#[test]
fn completion_rejects_duplicate_run_failure_pairs() {
    let failure = WireRunFailure {
        code: "wire.failure".to_owned(),
        diagnostic: "same failure".to_owned(),
    };
    let completion = WireCompletion {
        scenario_digests: vec![EvidenceDigest::from_bytes(b"scenario")],
        counts: WireOutcomeCounts {
            selected: 1,
            passed: 0,
            failed: 1,
            unavailable: 0,
            skipped: 0,
            disputed: 0,
        },
        run_failures: vec![failure.clone(), failure],
    };

    assert!(
        completion
            .validate()
            .unwrap_err()
            .contains("ordered by code and diagnostic")
    );
}

#[test]
fn same_run_failure_code_with_distinct_diagnostics_is_valid() {
    let completion = WireCompletion {
        scenario_digests: vec![EvidenceDigest::from_bytes(b"scenario")],
        counts: WireOutcomeCounts {
            selected: 1,
            passed: 0,
            failed: 1,
            unavailable: 0,
            skipped: 0,
            disputed: 0,
        },
        run_failures: vec![
            WireRunFailure {
                code: "wire.failure".to_owned(),
                diagnostic: "first".to_owned(),
            },
            WireRunFailure {
                code: "wire.failure".to_owned(),
                diagnostic: "second".to_owned(),
            },
        ],
    };

    assert!(completion.validate().is_ok());
}

#[test]
fn subject_revision_rejects_hidden_control_characters() {
    assert!(subject("abc123").validate().is_ok());
    assert!(subject("abc\n123").validate().is_err());
    assert!(subject(" abc123").validate().is_err());
}

#[test]
fn record_deserialization_rejects_unknown_fields() {
    let source = format!(r#"{{"record":"schema","schema":"{SCHEMA_ID}","extra":true}}"#);

    assert!(serde_json::from_str::<WireRecord>(&source).is_err());
}

#[test]
fn document_requires_the_exact_record_order() {
    let source = format!("{{\"record\":\"schema\",\"schema\":\"{SCHEMA_ID}\"}}\n");

    assert!(
        CanonicalWireDocument::parse(source.as_bytes())
            .unwrap_err()
            .to_string()
            .contains("schema then subject")
    );
}

#[test]
fn binding_digest_changes_with_payload_or_run_bytes() {
    let original = binding_digest(b"payload", b"run");

    assert_ne!(original, binding_digest(b"payload-tampered", b"run"));
    assert_ne!(original, binding_digest(b"payload", b"run-tampered"));
}
