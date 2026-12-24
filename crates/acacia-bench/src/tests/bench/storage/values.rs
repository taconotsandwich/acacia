use super::*;

fn stored(home: &Path, samples: Vec<Sample>) -> Run {
    store_run(home, samples);
    read(&home.join("runs/core.json")).unwrap()
}

#[test]
fn the_latest_run_is_shown_with_its_values_failures_and_absences() {
    let directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(directory.path());
    let error = latest_run_lines(&home, "core").unwrap_err();
    assert!(error.contains("no run of core"), "{error}");

    let mut broken = measurement();
    broken.id = "cpu.broken".into();
    broken.values.clear();
    broken.failed = Some("exit status 1".into());
    let mut noisy = measurement();
    noisy.id = "cpu.noisy".into();
    noisy.values = vec![900.0, 1_100.0, 1_000.0];
    noisy.inconclusive = Some("host is busy".into());
    let mut run = stored(&home, vec![measurement(), broken, noisy]);
    run.absent.insert("gpu.frame:nanoseconds".into(), "no adapter".into());
    let path = home.join("runs/core.json");
    write(&path, &run).unwrap();

    assert_eq!(
        latest_run_lines(&home, "core").unwrap(),
        [
            format!("RESULT {}", path.display()),
            "VALUE cpu.fixed-work (instructions) median=1000 min=1000 max=1000 n=5".to_owned(),
            "VALUE cpu.noisy (instructions) median=1000 min=900 max=1100 n=3".to_owned(),
            "FAILED cpu.broken (instructions): exit status 1".to_owned(),
            "INCONCLUSIVE cpu.noisy (instructions): host is busy".to_owned(),
            "ABSENT gpu.frame:nanoseconds: no adapter".to_owned(),
        ]
    );
}

#[test]
fn a_verdict_is_reported_against_the_sample_it_was_judged_by() {
    let directory = tempfile::tempdir().unwrap();
    let home = crate::test_support::namespace(directory.path());
    let counted = measurement();
    let mut timed = measurement();
    timed.id = "cpu.latency".into();
    timed.metric = crate::test_support::metric("nanoseconds");
    assert!(timed.metric.paired() && !counted.metric.paired());
    let mut sized = measurement();
    sized.metric = crate::test_support::metric("bytes");
    assert!(!sized.metric.paired());

    let mut earlier_timed = timed.clone();
    earlier_timed.values = vec![800.0; 5];
    let mut earlier_counted = counted.clone();
    earlier_counted.values = vec![900.0; 5];
    let baseline = Baseline {
        reason: "Accepted".into(),
        history: Vec::new(),
        recorded_at: "then".into(),
        run: stored(&home, vec![earlier_timed, earlier_counted]),
    };
    let mut run = stored(&home, vec![counted.clone(), timed.clone()]);

    let reference = |sample: &Sample, run: &Run, name: &str| {
        compared_reference(sample, run, &baseline, name).map(|found| found.values.clone())
    };
    assert_eq!(reference(&counted, &run, "reviewed"), Some(vec![900.0; 5]));
    assert_eq!(reference(&sized, &run, "reviewed"), None);
    assert_eq!(reference(&timed, &run, "reviewed"), None);

    let mut beside = timed.clone();
    beside.values = vec![700.0; 5];
    run.reference = Some(vec![beside]);
    run.baseline_name = Some("reviewed".into());
    assert_eq!(reference(&timed, &run, "reviewed"), Some(vec![700.0; 5]));
    assert_eq!(reference(&timed, &run, "other"), None);
    assert_eq!(reference(&counted, &run, "reviewed"), Some(vec![900.0; 5]));
}
