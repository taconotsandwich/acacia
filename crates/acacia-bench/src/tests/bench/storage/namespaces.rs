use super::*;

#[test]
fn baseline_names_are_local_to_a_selection_and_keep_reason_history() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    compare_all(home, "core", "source-inputs", "main", Some("first reason")).unwrap();
    let run: Run = read(&home.join("runs/core.json")).unwrap();
    write(&home.join("runs/network.json"), &run).unwrap();
    compare_all(
        home,
        "network",
        "source-inputs",
        "main",
        Some("network reason"),
    )
    .unwrap();
    compare_all(home, "core", "source-inputs", "main", Some("second reason")).unwrap();
    let core: Baseline = read(&baseline_path(home, "core", "main")).unwrap();
    let network: Baseline = read(&baseline_path(home, "network", "main")).unwrap();
    assert_eq!(core.reason, "second reason");
    assert_eq!(core.history.len(), 1);
    assert_eq!(core.history[0].1, "first reason");
    assert_eq!(network.reason, "network reason");
}

#[test]
fn new_cases_have_an_explicit_no_baseline_outcome() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store_run(home, vec![measurement()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("initial inventory"),
    )
    .unwrap();
    let previous = read_baseline(home, "core", "main").unwrap();
    let run: Run = read(&home.join("runs/core.json")).unwrap();
    let current = Sample {
        id: "new.case".into(),
        ..measurement()
    };
    assert_eq!(
        sample_verdict(&current, &run, &previous, "main").unwrap(),
        Verdict::Inconclusive("no baseline yet for new.case (instructions); re-run without --baseline, then set the baseline".into())
    );
}
