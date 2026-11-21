use super::*;

#[test]
fn a_failed_attempt_invalidates_latest_without_losing_history_baselines_or_raw_data() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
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
    let history = home.join("history").join(format!("{}.json", completed.id));
    let history_bytes = fs::read(&history).unwrap();
    let baseline = home.join("baselines/reviewed.json");
    let baseline_bytes = fs::read(&baseline).unwrap();
    let raw = home.join("raw").join(&completed.id);
    fs::create_dir_all(&raw).unwrap();
    fs::write(raw.join("callgrind.out"), "retained raw instruction counts").unwrap();

    let attempt = begin_run(
        home,
        "core",
        completed.artifact.clone(),
        Some("reviewed".into()),
    )
    .unwrap();
    let latest: Run = read(&home.join("runs/core.json")).unwrap();
    assert_eq!(latest.id, attempt.id);
    assert_ne!(latest.id, completed.id);
    assert!(latest.samples.is_empty());
    assert_eq!(latest.baseline_name.as_deref(), Some("reviewed"));
    for reason in [None, Some("Cannot accept a failed attempt")] {
        assert!(
            compare_all(home, "core", "source-inputs", "reviewed", reason)
                .unwrap_err()
                .contains("no completed measurements")
        );
    }
    assert_eq!(fs::read(history).unwrap(), history_bytes);
    assert_eq!(fs::read(baseline).unwrap(), baseline_bytes);
    assert_eq!(
        fs::read_to_string(raw.join("callgrind.out")).unwrap(),
        "retained raw instruction counts"
    );
    assert!(
        !home
            .join("history")
            .join(format!("{}.json", attempt.id))
            .exists()
    );
}

#[test]
fn completed_history_is_immutable_and_each_new_attempt_has_its_own_identity() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    store_run(home, vec![measurement()]);
    let mut completed: Run = read(&home.join("runs/core.json")).unwrap();
    let latest = publish_run(home, "core", &completed).unwrap();
    let history = home.join("history").join(format!("{}.json", completed.id));
    let snapshot = fs::read(&history).unwrap();
    assert_eq!(fs::read(&latest).unwrap(), snapshot);
    completed.samples[0].values = vec![2000.0; 5];
    assert!(
        publish_run(home, "core", &completed)
            .unwrap_err()
            .contains("immutable history")
    );
    assert_eq!(fs::read(&history).unwrap(), snapshot);
    assert_eq!(fs::read(&latest).unwrap(), snapshot);

    let mut next = begin_run(home, "core", completed.artifact.clone(), None).unwrap();
    next.samples = vec![measurement()];
    next.sample_targets = BTreeMap::from([("cpu.fixed-work".into(), "core".into())]);
    publish_run(home, "core", &next).unwrap();
    let selected: Run = read(&latest).unwrap();
    assert_eq!(selected.id, next.id);
    assert_ne!(selected.id, completed.id);
    assert_eq!(fs::read(history).unwrap(), snapshot);
    assert!(
        home.join("history")
            .join(format!("{}.json", next.id))
            .is_file()
    );
}

#[test]
fn changed_source_cannot_compare_or_replace_a_baseline_from_old_results() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    store_run(home, vec![measurement()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed current source"),
    )
    .unwrap();
    let baseline = home.join("baselines/reviewed.json");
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
    let home = directory.path();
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
        ..measurement()
    };
    store_run(
        home,
        vec![
            unavailable.clone(),
            Sample {
                id: "cpu.fixed-work.storage".into(),
                metric: Metric::Bytes,
                ..unavailable
            },
        ],
    );
    assert!(compare_all(home, "core", "source-inputs", "reviewed", None).unwrap());
}
