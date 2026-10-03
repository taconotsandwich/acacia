use std::collections::BTreeSet;

use super::*;
use crate::verify::AcceptancePartition;

#[test]
fn every_partition_selector_names_its_own_automated_target() {
    let mut targets = BTreeSet::new();
    for partition in AcceptancePartition::ALL {
        let target = automated_target(partition.selector()).unwrap();
        assert_eq!(target.to_string(), partition.selector());
        assert!(target.is_automated(), "{target}");
        assert!(targets.insert(target), "{target}");
    }
    assert_eq!(targets.len(), TARGETS.len());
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
