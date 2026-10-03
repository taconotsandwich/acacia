use std::collections::BTreeSet;

use super::*;

const PATH: &str = "target/acacia-dev/evidence/acceptance.ndjson";
const PASSED: &[u8] = include_bytes!(
    "../../../../acacia-acceptance/tests/fixtures/evidence/automated-headless-passed.ndjson"
);
const FAILED: &[u8] = include_bytes!(
    "../../../../acacia-acceptance/tests/fixtures/evidence/automated-headless-failed.ndjson"
);
const GPU: &[u8] = include_bytes!(
    "../../../../acacia-acceptance/tests/fixtures/evidence/automated-gpu-passed.ndjson"
);

fn target(selector: &str) -> ExecutionTarget {
    automated_target(selector).unwrap()
}

#[test]
fn every_partition_selector_names_its_own_automated_target() {
    let mut targets = BTreeSet::new();
    for target in TARGETS {
        assert_eq!(automated_target(&target.to_string()), Ok(target));
        assert!(target.is_automated(), "{target}");
        assert!(targets.insert(target), "{target}");
    }
    for selector in [
        "manual/headless",
        "automated/platform",
        "automated/headless/",
    ] {
        let error = automated_target(selector).unwrap_err();
        assert!(
            error.contains("unknown acceptance partition target"),
            "{error}"
        );
    }
}

#[test]
fn process_and_document_success_must_match() {
    assert!(require_matching_outcomes(true, true).is_ok());
    assert!(require_matching_outcomes(false, false).is_ok());
    for (process, document) in [(true, false), (false, true)] {
        let error = require_matching_outcomes(process, document).unwrap_err();
        assert!(error.contains("disagrees"), "{error}");
    }
}

#[test]
fn checks_the_named_document_for_the_named_target() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("acceptance.ndjson");
    let args = |target: &str| vec![target.to_owned(), path.to_str().unwrap().to_owned()];
    let error = qualify(args("automated/headless")).unwrap_err();
    assert!(error.starts_with("read acceptance evidence"), "{error}");
    std::fs::write(&path, "not NDJSON").unwrap();
    let error = qualify(args("automated/headless")).unwrap_err();
    assert!(error.contains("is invalid"), "{error}");
    let error = qualify(args("automated/nowhere")).unwrap_err();
    assert!(
        error.contains("unknown acceptance partition target"),
        "{error}"
    );
}

#[test]
fn takes_a_target_and_one_document() {
    for args in [
        Vec::new(),
        vec!["automated/headless".to_owned()],
        ["automated/headless", "a.ndjson", "b.ndjson"]
            .map(str::to_owned)
            .to_vec(),
    ] {
        assert_eq!(qualify(args).unwrap_err(), USAGE);
    }
}

#[test]
fn canonical_acceptance_process_rejects_a_valid_wrong_target_document() {
    let error = parse_document(PATH, GPU, target("automated/headless")).unwrap_err();
    assert!(error.contains("expected automated/headless"), "{error}");
}

#[test]
fn copied_canonical_documents_cannot_bypass_live_qualification() {
    let repository = tempfile::tempdir().unwrap();
    for (document, success) in [(PASSED, true), (FAILED, false)] {
        let envelope = parse_document(PATH, document, target("automated/headless")).unwrap();
        assert_eq!(envelope.is_success(), success);
        let error = qualify_outcome(repository.path(), PATH, &envelope, success).unwrap_err();
        assert!(error.contains("failed live qualification"), "{error}");
    }
}

#[test]
fn canonical_acceptance_process_uses_its_declared_partition() {
    let repository = tempfile::tempdir().unwrap();
    let envelope = parse_document(PATH, GPU, target("automated/gpu")).unwrap();
    let error = qualify_outcome(repository.path(), PATH, &envelope, true).unwrap_err();
    assert!(error.contains("failed live qualification"), "{error}");
}
