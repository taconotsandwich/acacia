//! A baseline one selection recorded judging another selection's run.

use super::*;

fn owned(target: &str, value: f64) -> Sample {
    Sample {
        id: format!("{target}.work"),
        values: vec![value; 5],
        ..measurement()
    }
}

fn program(target: &str) -> Program {
    Program {
        target: target.into(),
        executable: PathBuf::from("program"),
        arguments: Vec::new(),
        environment: BTreeMap::new(),
        working_directory: PathBuf::new(),
    }
}

/// Saves `samples` as the latest run of `selection`, each owned by the target
/// its id starts with.
fn store(home: &Path, selection: &str, samples: Vec<Sample>) {
    store_run(home, samples);
    let mut run: Run = read(&home.join("runs/core.json")).unwrap();
    for (sample, target) in &mut run.sample_targets {
        *target = sample.split('.').next().unwrap().to_owned();
    }
    run.artifact.programs = run.sample_targets.values().map(|target| program(target)).collect();
    write(&home.join("runs").join(format!("{selection}.json")), &run).unwrap();
}

fn accept(home: &Path, selection: &str, reason: &str) {
    compare_all(home, selection, "source-inputs", "main", Some(reason)).unwrap();
}

fn found(home: &Path, selection: &str, targets: &[&str]) -> Option<Baseline> {
    let targets = targets.iter().map(|target| (*target).to_owned()).collect();
    find_baseline(home, selection, "main", &targets).unwrap()
}

#[test]
fn a_target_is_judged_by_its_part_of_a_sets_baseline() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let mut skipped = owned("layout", 0.0);
    skipped.id = "layout.skipped".into();
    skipped.values.clear();
    skipped.inconclusive = Some("UNAVAILABLE tool".into());
    let mut other = skipped.clone();
    other.id = "audio.skipped".into();
    store(
        home,
        "counted",
        vec![owned("layout", 100.0), owned("audio", 7.0), skipped, other],
    );
    accept(home, "counted", "every counted target");

    let baseline = found(home, "layout", &["layout"]).unwrap();
    assert_eq!(baseline.reason, "every counted target");
    let ids = |run: &Run| run.samples.iter().map(|sample| sample.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&baseline.run), ["layout.work"]);
    assert_eq!(
        baseline.run.absent.keys().collect::<Vec<_>>(),
        ["layout.skipped:instructions"]
    );
    let programs = |run: &Run| {
        run.artifact
            .programs
            .iter()
            .map(|program| program.target.clone())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(programs(&baseline.run), BTreeSet::from(["layout".to_owned()]));
    assert_eq!(ids(&found(home, "pair", &["layout", "audio"]).unwrap().run).len(), 2);
    assert!(found(home, "network", &["network"]).is_none());

    store(home, "layout", vec![owned("layout", 104.0)]);
    assert!(!compare_all(home, "layout", "source-inputs", "main", None).unwrap());
    store(home, "layout", vec![owned("layout", 106.0)]);
    let error = compare_all(home, "layout", "source-inputs", "main", None).unwrap_err();
    assert!(error.contains("benchmark regression"), "{error}");
    store(home, "network", vec![owned("network", 1.0)]);
    assert!(compare_all(home, "network", "source-inputs", "main", None).unwrap());
}

#[test]
fn a_selections_own_baseline_comes_before_a_newer_one_of_another_selection() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store(home, "layout", vec![owned("layout", 100.0)]);
    accept(home, "layout", "its own");
    store(home, "counted", vec![owned("layout", 50.0), owned("audio", 7.0)]);
    accept(home, "counted", "the set");
    assert_eq!(found(home, "layout", &["layout"]).unwrap().reason, "its own");
    assert_eq!(found(home, "audio", &["audio"]).unwrap().reason, "the set");
}

#[test]
fn the_newest_of_several_sets_baselines_is_used_and_other_names_are_not() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    for (selection, recorded_at) in [("alpha", "2-1"), ("beta", "3-1"), ("gamma", "1-1")] {
        store(home, selection, vec![owned("layout", 100.0)]);
        accept(home, selection, selection);
        let path = baseline_path(home, selection, "main");
        let mut baseline: Baseline = read(&path).unwrap();
        baseline.recorded_at = recorded_at.into();
        write(&path, &baseline).unwrap();
    }
    store(home, "delta", vec![owned("layout", 100.0)]);
    compare_all(home, "delta", "source-inputs", "other", Some("another name")).unwrap();
    assert_eq!(found(home, "layout", &["layout"]).unwrap().reason, "beta");
}

#[test]
fn a_target_the_shared_baseline_lacks_has_no_baseline_yet_beside_a_judged_one() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store(home, "counted", vec![owned("layout", 100.0)]);
    accept(home, "counted", "without the network target");
    let pair = |layout: f64| vec![owned("layout", layout), owned("network", 1.0)];
    store(home, "pair", pair(100.0));
    let run: Run = read(&home.join("runs/pair.json")).unwrap();
    let baseline = found(home, "pair", &["layout", "network"]).unwrap();
    let verdict = |sample: &Sample| sample_verdict(sample, &run, &baseline, "main").unwrap();
    assert_eq!(verdict(&run.samples[0]), Verdict::Pass);
    assert_eq!(
        verdict(&run.samples[1]),
        Verdict::Inconclusive(
            "no baseline yet for network.work (instructions); re-run without --baseline, then set the baseline".into()
        )
    );
    assert!(compare_all(home, "pair", "source-inputs", "main", None).unwrap());
    store(home, "pair", pair(106.0));
    let error = compare_all(home, "pair", "source-inputs", "main", None).unwrap_err();
    assert!(error.contains("benchmark regression"), "{error}");
}

#[test]
fn a_baseline_that_recorded_another_environment_field_loads_and_names_it() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    store(home, "layout", vec![owned("layout", 100.0)]);
    accept(home, "layout", "recorded with one field more");
    let path = baseline_path(home, "layout", "main");
    let mut baseline: Baseline = read(&path).unwrap();
    baseline
        .run
        .artifact
        .fingerprint
        .insert("CARGO_BUILD_JOBS".into(), "8".into());
    write(&path, &baseline).unwrap();
    let run: Run = read(&home.join("runs/layout.json")).unwrap();
    assert_eq!(
        environment_difference(&run.artifact, &baseline.run.artifact, "layout", true).as_deref(),
        Some("layout: environment differs at CARGO_BUILD_JOBS: baseline=Some(\"8\"), current=None")
    );
    assert!(compare_all(home, "layout", "source-inputs", "main", None).unwrap());
}
