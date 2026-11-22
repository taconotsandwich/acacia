use super::*;

#[test]
fn noisy_time_cannot_fail_associated_counters_or_hide_independent_regressions() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let time = Sample {
        metric: crate::test_support::metric("nanoseconds"),
        values: vec![100.0; 5],
        ..measurement()
    };
    let counter = Sample {
        metric: crate::test_support::metric("count"),
        values: vec![0.0; 5],
        ..measurement()
    };
    let independent = Sample {
        id: "independent.bytes".into(),
        metric: crate::test_support::metric("bytes"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(
        home,
        vec![time.clone(), counter.clone(), independent.clone()],
    );
    let path = home.join("runs/core.json");
    let mut baseline: Run = read(&path).unwrap();
    baseline
        .sample_targets
        .insert(independent.id.clone(), "independent".into());
    write(&path, &baseline).unwrap();
    compare_all(
        home,
        "core",
        "source-inputs",
        "quiet",
        Some("Reviewed reserved-host run"),
    )
    .unwrap();
    let noisy = Sample {
        values: vec![1.0, 500.0, 20.0, 900.0, 30.0],
        ..time.clone()
    };
    let missed = Sample {
        values: vec![1.0; 5],
        ..counter.clone()
    };
    store_paired_run(
        home,
        vec![noisy, missed, independent.clone()],
        vec![time, counter],
        "quiet",
    );
    let mut run: Run = read(&path).unwrap();
    run.sample_targets
        .insert(independent.id.clone(), "independent".into());
    write(&path, &run).unwrap();
    assert!(
        compare_all(home, "core", "source-inputs", "quiet", None)
            .unwrap_err()
            .contains("regression")
    );
    run.samples
        .iter_mut()
        .find(|sample| sample.id == independent.id)
        .unwrap()
        .values = vec![106.0; 5];
    write(&path, &run).unwrap();
    assert!(
        compare_all(home, "core", "source-inputs", "quiet", None)
            .unwrap_err()
            .contains("regression")
    );
}

#[test]
fn inconclusive_time_does_not_hide_a_missing_counter_with_the_same_case_id() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let time = Sample {
        metric: crate::test_support::metric("nanoseconds"),
        values: vec![100.0; 5],
        ..measurement()
    };
    let bytes = Sample {
        metric: crate::test_support::metric("bytes"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_run(home, vec![time.clone(), bytes]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Reviewed time and byte outputs"),
    )
    .unwrap();
    store_run(
        home,
        vec![Sample {
            inconclusive: Some("busy host".into()),
            failed: None,
            ..time
        }],
    );
    assert!(
        compare_all(home, "core", "source-inputs", "reviewed", None)
            .unwrap_err()
            .contains("disappeared")
    );
}

#[test]
fn failed_or_out_of_bounds_references_are_inconclusive_and_named_as_references() {
    for gate in [ComparisonGate::All, ComparisonGate::LinuxInstructions] {
        for metric in ["nanoseconds", "bytes"] {
            for workload_failed in [true, false] {
                let directory = tempfile::tempdir().unwrap();
                let home = &crate::test_support::namespace(directory.path());
                let sample = Sample {
                    metric: crate::test_support::metric(metric),
                    values: vec![100.0; 5],
                    ..measurement()
                };
                store_run(home, vec![sample.clone()]);
                compare_all(
                    home,
                    "core",
                    "source-inputs",
                    "reviewed",
                    Some("Accepted fixed work"),
                )
                .unwrap();
                let reference = Sample {
                    failed: workload_failed
                        .then(|| "reference workload exited unsuccessfully".into()),
                    absolute_limit: (!workload_failed).then_some(50.0),
                    ..sample.clone()
                };
                let current = Sample {
                    inconclusive: Some("busy host".into()),
                    ..sample
                };
                store_paired_run(home, vec![current.clone()], vec![reference], "reviewed");
                let path = home.join("runs/core.json");
                let mut run: Run = read(&path).unwrap();
                run.artifact.fingerprint.insert("os".into(), "linux".into());
                let baseline_path = baseline_path(home, "core", "reviewed");
                let mut baseline: Baseline = read(&baseline_path).unwrap();
                baseline
                    .run
                    .artifact
                    .fingerprint
                    .insert("os".into(), "linux".into());
                write(&path, &run).unwrap();
                write(&baseline_path, &baseline).unwrap();
                assert!(
                    super::super::compare_run(
                        home,
                        "core",
                        "source-inputs",
                        "reviewed",
                        None,
                        gate
                    )
                    .unwrap(),
                    "gate={gate:?}, metric={metric}, workload_failed={workload_failed}"
                );
                assert!(matches!(
                    sample_verdict(&current, &run, &baseline, "reviewed").unwrap(),
                    Verdict::Inconclusive(reason)
                        if reason.starts_with("reference ")
                            && reason.contains(&current.id)
                            && if workload_failed {
                                reason.contains("FAILED: reference workload exited unsuccessfully")
                            } else {
                                reason.contains("LIMIT: absolute bound breached")
                            }
                ));
                let limited = Sample {
                    absolute_limit: Some(99.0),
                    ..current
                };
                assert_eq!(
                    sample_verdict(&limited, &run, &baseline, "reviewed").unwrap(),
                    Verdict::Regression
                );
            }
        }
    }
}

#[test]
fn a_missing_baseline_does_not_make_a_failed_reference_a_candidate_failure() {
    for gate in [ComparisonGate::All, ComparisonGate::LinuxInstructions] {
        let directory = tempfile::tempdir().unwrap();
        let home = &crate::test_support::namespace(directory.path());
        let sample = Sample {
            metric: crate::test_support::metric("nanoseconds"),
            values: vec![100.0; 5],
            ..measurement()
        };
        store_paired_run(
            home,
            vec![Sample {
                inconclusive: Some("busy host".into()),
                ..sample.clone()
            }],
            vec![Sample {
                failed: Some("reference program failed".into()),
                ..sample
            }],
            "missing",
        );
        assert!(
            super::super::compare_run(home, "core", "source-inputs", "missing", None, gate)
                .unwrap()
        );
    }
}

#[test]
fn accepting_conclusive_candidates_does_not_retain_a_failed_paired_reference() {
    let directory = tempfile::tempdir().unwrap();
    let home = &crate::test_support::namespace(directory.path());
    let sample = Sample {
        metric: crate::test_support::metric("nanoseconds"),
        values: vec![100.0; 5],
        ..measurement()
    };
    store_paired_run(
        home,
        vec![sample.clone()],
        vec![Sample {
            failed: Some("old reference failed".into()),
            ..sample.clone()
        }],
        "reviewed",
    );
    compare_all(
        home,
        "core",
        "source-inputs",
        "reviewed",
        Some("Accept conclusive candidate work"),
    )
    .unwrap();
    let baseline: Baseline = read(&baseline_path(home, "core", "reviewed")).unwrap();
    assert_eq!(baseline.run.samples.len(), 1);
    assert_eq!(baseline.run.samples[0].values, sample.values);
    assert!(baseline.run.reference.is_none());
}
