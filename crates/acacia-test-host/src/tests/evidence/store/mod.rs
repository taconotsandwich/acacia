use super::*;
use crate::evidence::Evidence;
use acacia_test::{FailureKind, SnapshotTolerance, TestCommand};
use std::sync::Arc;

#[test]
fn portable_evidence_compares_reviewed_bytes_and_retains_source_clock_and_diff() {
    let store = Arc::new(MemoryEvidenceStore::new(BTreeMap::new()).unwrap());
    store.create_dir_all(Path::new("/project")).unwrap();
    let command = |value| TestCommand::MatchSnapshot {
        name: "score".into(),
        value,
        tolerance: SnapshotTolerance::default(),
        source: Some(acacia_test::SourceLocation {
            file: "Cases.cs".into(),
            line: 42,
        }),
    };
    let mut baseline = Evidence::with_store(
        "/update".into(),
        Path::new("/project"),
        "case",
        true,
        store.clone(),
    )
    .unwrap();
    baseline.accept(command(10.into()), 1, 0).unwrap();
    assert!(baseline.validate().is_empty());
    let reviewed = store
        .snapshot()
        .into_iter()
        .filter(|(path, _)| path.starts_with("/project"))
        .collect();
    let isolated = Arc::new(MemoryEvidenceStore::new(reviewed).unwrap());
    let mut actual = Evidence::with_store(
        "/artifacts".into(),
        Path::new("/project"),
        "case",
        false,
        isolated.clone(),
    )
    .unwrap();
    actual.accept(command(9.into()), 4, 2).unwrap();
    let failures = actual.validate();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, FailureKind::Assertion);
    assert_eq!(failures[0].source.as_ref().unwrap().line, 42);
    assert_eq!(failures[0].frame, Some(4));
    assert_eq!(failures[0].fixed_tick, Some(2));
    let diff = isolated
        .read(Path::new("/artifacts/snapshots/score.diff.json"))
        .unwrap();
    let diff: serde_json::Value = serde_json::from_slice(&diff).unwrap();
    assert_eq!(diff[0]["expected"], 10);
    assert_eq!(diff[0]["actual"], 9);
    assert!(isolated.exists(Path::new("/artifacts/logs.json")));
}

#[test]
fn memory_storage_refuses_traversal_and_file_directory_collisions() {
    let store = MemoryEvidenceStore::new(BTreeMap::new()).unwrap();
    for invalid in ["relative", "/root/../escape"] {
        assert!(store.create_dir_all(Path::new(invalid)).is_err());
        assert!(store.write(Path::new(invalid), b"bytes").is_err());
    }
    store.write(Path::new("/file"), b"original").unwrap();
    assert!(store.create_dir_all(Path::new("/file/child")).is_err());
    assert!(store.write(Path::new("/missing/child"), b"bytes").is_err());
    assert!(store.write(Path::new("/"), b"bytes").is_err());
    assert_eq!(store.read(Path::new("/file")).unwrap(), b"original");
}
