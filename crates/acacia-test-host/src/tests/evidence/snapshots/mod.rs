use super::*;
use serde_json::json;

#[test]
fn baselines_change_only_with_explicit_update_and_failures_retain_actual_and_diff() {
    let project = tempfile::tempdir().unwrap();
    let make = |run: &str, update| {
        SnapshotStore::new(
            project.path(),
            &project.path().join(run),
            "case",
            update,
            Arc::new(super::super::FileEvidenceStore),
        )
        .unwrap()
    };
    let expected = json!({"health": 10, "position": [1.0, 2.0]});
    let mut artifacts = Vec::new();
    let missing = make("missing", false)
        .compare(
            "player",
            &expected,
            SnapshotTolerance::default(),
            &mut artifacts,
        )
        .unwrap_err();
    assert_eq!(missing.kind, FailureKind::Assertion);
    assert!(!project.path().join("tests/baselines").exists());
    assert_eq!(artifacts.len(), 1);
    assert!(Path::new(&artifacts[0]).is_file());
    make("update", true)
        .compare(
            "player",
            &expected,
            SnapshotTolerance::default(),
            &mut artifacts,
        )
        .unwrap();
    make("matching", false)
        .compare(
            "player",
            &expected,
            SnapshotTolerance::default(),
            &mut artifacts,
        )
        .unwrap();
    let changed = json!({"health": 9, "position": [1.0, 2.0]});
    let difference = make("changed", false)
        .compare(
            "player",
            &changed,
            SnapshotTolerance::default(),
            &mut artifacts,
        )
        .unwrap_err();
    assert_eq!(difference.expected.as_deref(), Some(&expected));
    assert!(artifacts.last().unwrap().ends_with("player.diff.json"));
    make("still-original", false)
        .compare(
            "player",
            &expected,
            SnapshotTolerance::default(),
            &mut artifacts,
        )
        .unwrap();
}

#[test]
fn invalid_names_cannot_write_outside_snapshot_directories() {
    let project = tempfile::tempdir().unwrap();
    let store = SnapshotStore::new(
        project.path(),
        &project.path().join("artifacts"),
        "case",
        true,
        Arc::new(super::super::FileEvidenceStore),
    )
    .unwrap();
    for name in ["", "../escape", "/absolute"] {
        assert!(
            store
                .compare(
                    name,
                    &Value::Null,
                    SnapshotTolerance::default(),
                    &mut Vec::new()
                )
                .is_err()
        );
    }
    assert!(!project.path().join("artifacts").exists());
    assert!(!project.path().join("tests").exists());
}

#[cfg(unix)]
#[test]
fn external_baseline_symlinks_are_rejected_before_creating_directories() {
    let project = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), project.path().join("tests")).unwrap();
    let store = SnapshotStore::new(
        project.path(),
        &project.path().join("artifacts"),
        "case",
        true,
        Arc::new(super::super::FileEvidenceStore),
    )
    .unwrap();
    let failure = store
        .compare(
            "nested/state",
            &Value::Null,
            SnapshotTolerance::default(),
            &mut Vec::new(),
        )
        .unwrap_err();
    assert_eq!(failure.kind, FailureKind::Infrastructure);
    assert!(!outside.path().join("baselines").exists());
}
