use super::*;

#[test]
fn an_unstarted_attempt_preserves_latest_baselines_and_raw_data() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    let completed: Run = read(&home.join("runs/core.json")).unwrap();
    publish_run(home, "core", &completed).unwrap();
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Accepted the completed fixed-work run"),
    )
    .unwrap();
    let latest_bytes = fs::read(home.join("runs/core.json")).unwrap();
    let baseline = baseline_path(home, "core", "reviewed");
    let baseline_bytes = fs::read(&baseline).unwrap();
    let raw = home.join("raw").join(&completed.id);
    fs::create_dir_all(&raw).unwrap();
    fs::write(raw.join("callgrind.out"), "retained raw instruction counts").unwrap();

    let attempt = Run {
        id: identity(),
        samples: Vec::new(),
        ..completed.clone()
    };
    let latest: Run = read(&home.join("runs/core.json")).unwrap();
    assert_eq!(latest.id, completed.id);
    assert_ne!(attempt.id, completed.id);
    assert!(attempt.samples.is_empty());
    assert_eq!(fs::read(home.join("runs/core.json")).unwrap(), latest_bytes);
    assert_eq!(fs::read(baseline).unwrap(), baseline_bytes);
    assert_eq!(
        fs::read_to_string(raw.join("callgrind.out")).unwrap(),
        "retained raw instruction counts"
    );
    assert!(!home.join("raw").join(&attempt.id).exists());
    assert!(!home.join("history").exists());
}

#[test]
fn latest_results_replace_old_runs_and_baselines_retain_their_inputs_and_reason() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    let completed: Run = read(&home.join("runs/core.json")).unwrap();
    let latest = publish_run(home, "core", &completed).unwrap();
    let old_raw = home.join("raw").join(&completed.id);
    fs::create_dir_all(&old_raw).unwrap();
    fs::write(old_raw.join("counts"), "accepted counts").unwrap();
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Accepted the first completed run"),
    )
    .unwrap();
    let baseline_path = baseline_path(home, "core", "reviewed");
    let accepted: Baseline = read(&baseline_path).unwrap();
    let next_directory = home.join("artifacts/next-preparation");
    fs::create_dir_all(&next_directory).unwrap();
    write(
        &next_directory.join("objects.json"),
        &BTreeMap::<String, String>::new(),
    )
    .unwrap();
    let next = Run {
        id: identity(),
        artifact: Artifact {
            id: "next-preparation".into(),
            directory: next_directory,
            ..completed.artifact.clone()
        },
        ..completed.clone()
    };
    publish_run(home, "core", &next).unwrap();
    let selected: Run = read(&latest).unwrap();
    assert_eq!(selected.id, next.id);
    assert_ne!(selected.id, completed.id);
    assert_eq!(fs::read_dir(home.join("runs")).unwrap().count(), 1);
    assert!(!home.join("history").exists());
    let retained: Baseline = read(&baseline_path).unwrap();
    assert_eq!(retained.run.id, completed.id);
    assert_eq!(retained.reason, "Accepted the first completed run");
    assert_eq!(retained.run.samples[0].values, completed.samples[0].values);
    assert!(retained.run.artifact.directory.is_dir());
    assert!(old_raw.join("counts").is_file());
    assert!(!completed.artifact.directory.exists());

    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed the replacement run"),
    )
    .unwrap();
    let replaced: Baseline = read(&baseline_path).unwrap();
    assert_eq!(replaced.run.id, next.id);
    assert_eq!(replaced.reason, "Reviewed the replacement run");
    assert_eq!(
        replaced.history,
        vec![(accepted.recorded_at, accepted.reason)]
    );
    assert!(!accepted.run.artifact.directory.exists());
    assert!(!old_raw.exists());
    assert!(!home.join("history").exists());
}

#[test]
fn changed_source_cannot_compare_or_replace_a_baseline_from_old_results() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed current source"),
    )
    .unwrap();
    let baseline = baseline_path(home, "core", "reviewed");
    let original = fs::read(&baseline).unwrap();
    for reason in [None, Some("Cannot accept results from an older source")] {
        assert!(
            compare_all(home, "core", "changed-source", "reviewed", reason)
                .unwrap_err()
                .contains("source changed")
        );
    }
    assert_eq!(fs::read(baseline).unwrap(), original);
}

#[test]
fn an_unavailable_case_prefix_can_represent_missing_secondary_measurements() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let measured = Sample {
        id: "cpu.fixed-work.child".into(),
        ..measurement()
    };
    store_run(home, vec![measured]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed the complete child measurements"),
    )
    .unwrap();
    let unavailable = Sample {
        id: "cpu.fixed-work".into(),
        values: Vec::new(),
        inconclusive: Some("UNAVAILABLE linux".into()),
        failed: None,
        ..measurement()
    };
    store_run(
        home,
        vec![
            unavailable.clone(),
            Sample {
                id: "cpu.fixed-work.storage".into(),
                metric: crate::test_support::metric("bytes"),
                ..unavailable
            },
        ],
    );
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
}

#[test]
fn unreadable_foreign_namespaces_preserve_shared_inputs_and_allow_publication() {
    for contents in [None, Some("{")] {
        let directory = tempfile::tempdir().unwrap();
        let home = &crate::test_support::namespace(directory.path());
        let global = namespace::global(home);
        let foreign_root = directory.path().join("foreign-source");
        fs::create_dir(&foreign_root).unwrap();
        let foreign = namespace::Namespace::open(&global, &foreign_root, "run").unwrap();
        let metadata = foreign.directory.join("namespace.json");
        fs::remove_file(&metadata).unwrap();
        if let Some(contents) = contents {
            fs::write(&metadata, contents).unwrap();
        }
        let object = global.join("objects").join("a".repeat(64));
        fs::create_dir_all(object.parent().unwrap()).unwrap();
        fs::write(&object, "possibly referenced by unreadable namespace").unwrap();
        store_run(home, vec![measurement()]);
        let completed: Run = read(&home.join("runs/core.json")).unwrap();
        let orphan = home.join("artifacts/orphan");
        fs::create_dir(&orphan).unwrap();

        let published = publish_run(home, "core", &completed).unwrap();

        assert_eq!(read::<Run>(&published).unwrap().id, completed.id);
        assert!(foreign.directory.is_dir());
        assert!(object.is_file());
        assert!(completed.artifact.directory.is_dir());
        assert!(!orphan.exists());
    }
}
