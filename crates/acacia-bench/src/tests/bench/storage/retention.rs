use super::*;
use crate::bench::storage::Run;
use serde_json::json;

fn run(home: &Path, run: &str, artifact: &str) -> Run {
    serde_json::from_value(json!({
        "id": run,
        "artifact": {
            "id": artifact,
            "directory": home.join("artifacts").join(artifact),
            "provenance": "test-source",
            "fingerprint": {},
            "programs": [{
                "target": "workload",
                "executable": home.join("artifacts").join(artifact).join("program"),
                "working_directory": home.join("artifacts").join(artifact),
                "arguments": [],
                "environment": {}
            }]
        },
        "samples": [],
        "reference": null,
        "baseline_name": null,
        "sample_targets": {},
        "absent": {}
    }))
    .unwrap()
}

fn directories(home: &Path, category: &str, names: &[&str]) {
    for name in names {
        fs::create_dir_all(home.join(category).join(name)).unwrap();
        fs::write(home.join(category).join(name).join("evidence"), name).unwrap();
    }
}

#[test]
fn retain_latest_results_live_baselines_and_current_preparations() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let latest = run(home, "latest-run", "latest-artifact");
    let baseline = run(home, "baseline-run", "baseline-artifact");
    let prepared = run(home, "unused-run", "prepared-artifact").artifact;
    super::super::write(&home.join("runs/cpu.json"), &latest).unwrap();
    super::super::write(&home.join("prepared/cpu.json"), &prepared).unwrap();
    super::super::write(
        &namespace::global(home).join("baselines/cpu/accepted.json"),
        &json!({
            "reason": "Accepted instruction counts",
            "recorded_at": "today",
            "history": [["yesterday", "Old reason"]],
            "run": baseline
        }),
    )
    .unwrap();
    directories(
        home,
        "artifacts",
        &["latest-artifact", "baseline-artifact", "prepared-artifact", "obsolete"],
    );
    directories(home, "raw", &["latest-run", "baseline-run", "obsolete"]);

    prune(home).unwrap();

    for name in ["latest-artifact", "baseline-artifact", "prepared-artifact"] {
        assert!(home.join("artifacts").join(name).is_dir());
    }
    assert!(!home.join("artifacts/obsolete").exists());
    for name in ["latest-run", "baseline-run"] {
        assert!(home.join("raw").join(name).is_dir());
    }
    assert!(!home.join("raw/obsolete").exists());
}

#[test]
fn replacing_a_baseline_releases_its_previous_run_and_artifact() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let baseline = namespace::global(home).join("baselines/cpu/accepted.json");
    let write_baseline = |id, artifact| {
        super::super::write(
            &baseline,
            &json!({
                "reason": "Updated baseline",
                "recorded_at": "now",
                "history": [["before", "Previous reason"]],
                "run": run(home, id, artifact)
            }),
        )
        .unwrap();
    };
    directories(home, "artifacts", &["old-artifact", "new-artifact"]);
    directories(home, "raw", &["old-run", "new-run"]);
    write_baseline("old-run", "old-artifact");
    prune(home).unwrap();
    assert!(home.join("artifacts/old-artifact").exists());
    write_baseline("new-run", "new-artifact");
    directories(home, "artifacts", &["new-artifact"]);
    directories(home, "raw", &["new-run"]);
    prune(home).unwrap();
    assert!(!home.join("artifacts/old-artifact").exists());
    assert!(!home.join("raw/old-run").exists());
    assert!(home.join("artifacts/new-artifact").exists());
    assert!(home.join("raw/new-run").exists());
}

#[test]
fn unreadable_root_manifests_preserve_inputs_without_failing_collection() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    directories(home, "artifacts", &["unpublished"]);
    fs::create_dir_all(home.join("runs")).unwrap();
    fs::write(home.join("runs/broken.json"), "{").unwrap();
    prune(home).unwrap();
    assert!(home.join("artifacts/unpublished").is_dir());
}

#[test]
fn program_directories_keep_shared_preparations_reachable() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let mut current = run(home, "current-run", "current-artifact");
    current.artifact.programs[0].working_directory = home.join("artifacts/shared-inputs");
    current.artifact.programs[0].executable = home.join("artifacts/shared-binary/program");
    super::super::write(&home.join("runs/cpu.json"), &current).unwrap();
    directories(
        home,
        "artifacts",
        &["current-artifact", "shared-inputs", "shared-binary", "obsolete"],
    );
    prune(home).unwrap();
    for name in ["current-artifact", "shared-inputs", "shared-binary"] {
        assert!(home.join("artifacts").join(name).exists());
    }
    assert!(!home.join("artifacts/obsolete").exists());
}

#[cfg(unix)]
#[test]
fn collection_unlinks_orphans_without_following_symlinks() {
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());
    let outside = temporary.path().join("outside");
    fs::create_dir_all(home.join("artifacts")).unwrap();
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), "outside benchmark storage").unwrap();
    std::os::unix::fs::symlink(&outside, home.join("artifacts/orphan")).unwrap();
    prune(&home).unwrap();
    assert!(!home.join("artifacts/orphan").exists());
    assert!(outside.join("keep").exists());
}

#[test]
fn missing_storage_categories_are_harmless() {
    let temporary = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(temporary.path());
    prune(&home).unwrap();
}

#[test]
fn retain_shared_objects_while_a_latest_result_or_baseline_uses_them() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let current = run(home, "current-run", "current-artifact");
    super::super::write(&home.join("runs/cpu.json"), &current).unwrap();
    directories(home, "artifacts", &["current-artifact", "obsolete-artifact"]);
    fs::create_dir_all(namespace::global(home).join("objects")).unwrap();
    let shared = "a".repeat(64);
    let unused = "b".repeat(64);
    fs::write(namespace::global(home).join("objects").join(&shared), "shared binary").unwrap();
    fs::write(namespace::global(home).join("objects").join(&unused), "obsolete binary").unwrap();
    fs::hard_link(
        namespace::global(home).join("objects").join(&shared),
        home.join("artifacts/current-artifact/program"),
    )
    .unwrap();
    super::super::write(
        &home.join("artifacts/current-artifact/objects.json"),
        &BTreeMap::from([("program", &shared)]),
    )
    .unwrap();
    super::super::write(
        &home.join("artifacts/obsolete-artifact/objects.json"),
        &BTreeMap::from([("program", &unused)]),
    )
    .unwrap();

    prune(home).unwrap();

    assert!(namespace::global(home).join("objects").join(&shared).is_file());
    assert!(!namespace::global(home).join("objects").join(&unused).exists());
    assert_eq!(
        fs::read_to_string(home.join("artifacts/current-artifact/program")).unwrap(),
        "shared binary"
    );
    fs::remove_file(home.join("runs/cpu.json")).unwrap();
    prune(home).unwrap();
    assert!(!namespace::global(home).join("objects").join(&shared).exists());
    assert!(!home.join("artifacts/current-artifact").exists());
}

#[test]
fn malformed_reachable_object_inventory_preserves_inputs_without_failing_collection() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let current = run(home, "current-run", "current-artifact");
    super::super::write(&home.join("runs/cpu.json"), &current).unwrap();
    directories(home, "artifacts", &["current-artifact", "obsolete-artifact"]);
    super::super::write(
        &home.join("artifacts/current-artifact/objects.json"),
        &BTreeMap::from([("program", "../outside")]),
    )
    .unwrap();
    prune(home).unwrap();
    assert!(home.join("artifacts/obsolete-artifact").is_dir());
}

#[test]
fn newer_metric_schemas_do_not_prevent_reference_collection() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let baseline = namespace::global(home).join("baselines/cpu/future.json");
    let mut future = serde_json::to_value(run(home, "future-run", "future-artifact")).unwrap();
    future["samples"] = json!([{
        "id": "cpu", "metric": {"name": "count", "definition": {
            "unit": "count", "direction": "lower", "relative_threshold": 0.0,
            "future_noise_policy": {"distribution": "new"}
        }}, "values": [1], "absolute_limit": null, "minimum_limit": null,
        "inconclusive": null, "failed": null
    }]);
    super::super::write(
        &baseline,
        &json!({
            "reason": "Newer worktree baseline", "recorded_at": "future", "history": [], "run": future
        }),
    )
    .unwrap();
    assert!(read::<super::super::Baseline>(&baseline).is_err());
    directories(home, "artifacts", &["future-artifact", "obsolete"]);
    prune(home).unwrap();
    assert!(home.join("artifacts/future-artifact").is_dir());
    assert!(!home.join("artifacts/obsolete").exists());
}

#[test]
fn unreadable_baselines_preserve_unknown_references_and_publication() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let global = namespace::global(home);
    directories(home, "artifacts", &["unknown-input", "latest-input"]);
    directories(&global, "baseline-inputs", &["unknown-baseline"]);
    fs::create_dir_all(global.join("baselines/cpu")).unwrap();
    fs::create_dir_all(global.join("objects")).unwrap();
    fs::write(global.join("objects").join("c".repeat(64)), "unknown shared input").unwrap();
    fs::write(global.join("baselines/cpu/broken.json"), "{").unwrap();

    let current = run(home, "latest-run", "latest-input");
    let published = super::super::publish_run(home, "cpu", &current).unwrap();
    assert!(published.is_file());
    assert!(home.join("artifacts/unknown-input").is_dir());
    assert!(global.join("baseline-inputs/unknown-baseline").is_dir());
    assert!(global.join("objects").join("c".repeat(64)).is_file());
}

#[test]
fn unreadable_preparation_files_do_not_block_latest_run_publication() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    directories(home, "artifacts", &["unreadable-preparation", "latest-input"]);
    fs::create_dir_all(home.join("prepared")).unwrap();
    fs::write(home.join("prepared/broken.json"), "not json").unwrap();
    let current = run(home, "latest-run", "latest-input");
    assert!(super::super::publish_run(home, "cpu", &current).unwrap().is_file());
    assert!(home.join("artifacts/unreadable-preparation").is_dir());
}

#[test]
fn current_registry_targets_release_removed_preparation_descriptors() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let retained = run(home, "retained-run", "retained-artifact").artifact;
    let mut removed = run(home, "removed-run", "removed-artifact").artifact;
    removed.programs[0].target = "removed".into();
    for (name, artifact) in [
        ("target-workload", &retained),
        ("target-removed", &removed),
        ("set-overlapping", &removed),
        ("set-current", &retained),
    ] {
        super::super::write(&home.join("prepared").join(format!("{name}.json")), artifact).unwrap();
    }
    directories(home, "artifacts", &["retained-artifact", "removed-artifact"]);
    prune_current_targets(home, &BTreeSet::from(["workload".into()])).unwrap();
    prune(home).unwrap();
    assert!(home.join("prepared/target-workload.json").is_file());
    assert!(home.join("prepared/set-current.json").is_file());
    assert!(!home.join("prepared/target-removed.json").exists());
    assert!(!home.join("prepared/set-overlapping.json").exists());
    assert!(home.join("artifacts/retained-artifact").exists());
    assert!(!home.join("artifacts/removed-artifact").exists());
}

#[cfg(unix)]
#[test]
fn missing_worktree_reports_non_not_found_git_directory_error() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let blocker = temporary.path().join("blocker");
    fs::write(&blocker, "file").unwrap();
    let metadata_path = home.join("namespace.json");
    let mut metadata: serde_json::Value = super::super::read(&metadata_path).unwrap();
    metadata["root"] = json!(temporary.path().join("missing-worktree"));
    metadata["git_directory"] = json!(blocker.join("git"));
    super::super::write(&metadata_path, &metadata).unwrap();
    let error = missing_worktree(home).unwrap_err();
    assert!(error.contains("Git directory"), "{error}");
}

#[test]
fn an_artifact_that_cannot_be_inspected_is_an_error() {
    let mut objects = BTreeSet::new();
    let error = collect_objects(Path::new("artifact\0"), &mut objects).unwrap_err();
    assert!(error.starts_with("inspect artifact"), "{error}");
}
