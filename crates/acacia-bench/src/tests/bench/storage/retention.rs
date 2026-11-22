use super::*;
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
        "sample_targets": {}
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
        &[
            "latest-artifact",
            "baseline-artifact",
            "prepared-artifact",
            "obsolete",
        ],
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
fn unreadable_root_manifests_prevent_collection() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    directories(home, "artifacts", &["unpublished"]);
    fs::create_dir_all(home.join("runs")).unwrap();
    fs::write(home.join("runs/broken.json"), "{").unwrap();
    assert!(prune(home).unwrap_err().contains("broken.json"));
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
        &[
            "current-artifact",
            "shared-inputs",
            "shared-binary",
            "obsolete",
        ],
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
    directories(
        home,
        "artifacts",
        &["current-artifact", "obsolete-artifact"],
    );
    fs::create_dir_all(namespace::global(home).join("objects")).unwrap();
    let shared = "a".repeat(64);
    let unused = "b".repeat(64);
    fs::write(
        namespace::global(home).join("objects").join(&shared),
        "shared binary",
    )
    .unwrap();
    fs::write(
        namespace::global(home).join("objects").join(&unused),
        "obsolete binary",
    )
    .unwrap();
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

    assert!(
        namespace::global(home)
            .join("objects")
            .join(&shared)
            .is_file()
    );
    assert!(
        !namespace::global(home)
            .join("objects")
            .join(&unused)
            .exists()
    );
    assert_eq!(
        fs::read_to_string(home.join("artifacts/current-artifact/program")).unwrap(),
        "shared binary"
    );
    fs::remove_file(home.join("runs/cpu.json")).unwrap();
    prune(home).unwrap();
    assert!(
        !namespace::global(home)
            .join("objects")
            .join(&shared)
            .exists()
    );
    assert!(!home.join("artifacts/current-artifact").exists());
}

#[test]
fn malformed_reachable_object_inventory_prevents_collection() {
    let temporary = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(temporary.path());
    let current = run(home, "current-run", "current-artifact");
    super::super::write(&home.join("runs/cpu.json"), &current).unwrap();
    directories(
        home,
        "artifacts",
        &["current-artifact", "obsolete-artifact"],
    );
    super::super::write(
        &home.join("artifacts/current-artifact/objects.json"),
        &BTreeMap::from([("program", "../outside")]),
    )
    .unwrap();
    assert!(prune(home).unwrap_err().contains("invalid object identity"));
    assert!(home.join("artifacts/obsolete-artifact").is_dir());
}
