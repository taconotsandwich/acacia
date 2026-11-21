use super::*;

#[test]
fn noisy_time_cannot_fail_associated_counters_or_hide_independent_regressions() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    let time = Sample {
        metric: Metric::Nanoseconds,
        values: vec![100.0; 5],
        ..measurement()
    };
    let counter = Sample {
        metric: Metric::Count,
        values: vec![0.0; 5],
        ..measurement()
    };
    let independent = Sample {
        id: "independent.bytes".into(),
        metric: Metric::Bytes,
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
    let home = directory.path();
    let time = Sample {
        metric: Metric::Nanoseconds,
        values: vec![100.0; 5],
        ..measurement()
    };
    let bytes = Sample {
        metric: Metric::Bytes,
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
            ..time
        }],
    );
    assert!(
        compare_all(home, "core", "source-inputs", "reviewed", None)
            .unwrap_err()
            .contains("disappeared")
    );
}
