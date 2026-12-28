use super::*;

#[test]
fn processed_removals_prune_known_subtrees_without_forgetting_siblings() {
    let mut known = BTreeSet::from([
        "assets/group".to_string(),
        "assets/group/a.gltf".to_string(),
        "assets/group/nested/input.bin".to_string(),
        "assets/group-sibling/b.gltf".to_string(),
    ]);
    record_known_path(&mut known, "assets/group", EventState::Removed);
    assert_eq!(known, BTreeSet::from(["assets/group-sibling/b.gltf".to_string()]));
    record_known_path(&mut known, "assets/renamed/a.gltf", EventState::Present);
    record_known_path(&mut known, "assets/renamed", EventState::Removed);
    record_known_path(&mut known, "assets/final/a.gltf", EventState::Present);
    assert_eq!(
        known,
        BTreeSet::from([
            "assets/group-sibling/b.gltf".to_string(),
            "assets/final/a.gltf".to_string(),
        ])
    );
    record_known_path(&mut known, "assets", EventState::Removed);
    assert!(known.is_empty());
}

#[test]
fn indexed_missing_paths_are_reconciled_without_becoming_permanent_known_history() {
    let project = tempfile::tempdir().expect("project");
    std::fs::create_dir(project.path().join("assets")).expect("assets directory");
    std::fs::write(project.path().join("assets/current.gltf"), "source").expect("source");
    let mut known = BTreeSet::from(["assets/current.gltf".to_string()]);
    let mut candidates = known.clone();
    candidates.insert("assets/indexed-missing.bin".to_string());
    let changes = reconcile_paths(project.path(), &ProjectIgnore::empty(project.path()), candidates)
        .expect("reconcile indexed input");
    assert!(changes.contains(&("assets/indexed-missing.bin".to_string(), EventState::Removed)));
    for (path, state) in changes {
        record_known_path(&mut known, &path, state);
    }
    assert_eq!(known, BTreeSet::from(["assets/current.gltf".to_string()]));
}

#[test]
fn reconciliation_includes_current_sources_and_missing_indexed_inputs() {
    let project = tempfile::tempdir().expect("project");
    std::fs::create_dir(project.path().join("assets")).expect("assets directory");
    std::fs::write(project.path().join("assets/hero.gltf"), "source").expect("source");
    let paths = BTreeSet::from([
        "assets/hero.gltf".to_string(),
        "assets/missing.bin".to_string(),
        "assets/.generated.registry".to_string(),
    ]);
    assert_eq!(
        reconcile_paths(project.path(), &ProjectIgnore::empty(project.path()), paths).expect("scan"),
        vec![
            ("assets/hero.gltf".to_string(), EventState::Present),
            ("assets/missing.bin".to_string(), EventState::Removed),
        ]
    );
}

#[test]
fn an_unreadable_scan_is_not_reported_as_a_missing_source() {
    let project = tempfile::tempdir().expect("project");
    std::fs::write(project.path().join("assets"), "not a directory").expect("block directory");
    assert!(
        reconcile_paths(
            project.path(),
            &ProjectIgnore::empty(project.path()),
            BTreeSet::from(["assets/hero.gltf".to_string()]),
        )
        .is_err()
    );
}

#[test]
fn reconciliation_marks_acaciaignore_matches_as_removed() {
    let project = tempfile::tempdir().expect("project");
    std::fs::create_dir(project.path().join("assets")).expect("assets directory");
    std::fs::write(project.path().join("assets/keep.gltf"), "source").expect("keep");
    std::fs::write(project.path().join("assets/scratch.gltf"), "source").expect("scratch");
    std::fs::write(project.path().join(".acaciaignore"), "scratch.gltf\n").expect("write ignore");
    let ignore = ProjectIgnore::load(project.path()).expect("load ignore");
    let paths = BTreeSet::from(["assets/keep.gltf".to_string(), "assets/scratch.gltf".to_string()]);
    assert_eq!(
        reconcile_paths(project.path(), &ignore, paths).expect("reconcile"),
        vec![
            ("assets/keep.gltf".to_string(), EventState::Present),
            ("assets/scratch.gltf".to_string(), EventState::Removed),
        ]
    );
}
