use super::*;

fn partial_samples() -> Vec<Sample> {
    vec![
        measurement(),
        Sample {
            id: "gpu.frame".into(),
            metric: crate::test_support::metric("gpu-nanoseconds"),
            values: Vec::new(),
            inconclusive: Some("UNAVAILABLE gpu".into()),
            failed: None,
            ..measurement()
        },
        Sample {
            id: "time.frame".into(),
            metric: crate::test_support::metric("nanoseconds"),
            values: vec![100.0],
            ..measurement()
        },
    ]
}

#[test]
fn partial_baselines_keep_qualified_samples_and_reasons_for_omissions() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    store_run(home, partial_samples());
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Review available fixed work"),
    )
    .unwrap();

    let baseline = read_baseline(home, "core", "main").unwrap();
    assert_eq!(baseline.run.samples.len(), 1);
    assert_eq!(baseline.run.samples[0].id, "cpu.fixed-work");
    assert_eq!(
        baseline.run.absent["gpu.frame:gpu-nanoseconds"],
        "UNAVAILABLE gpu"
    );
    assert_eq!(
        baseline.run.absent["time.frame:nanoseconds"],
        "need at least five independent repeats"
    );
    assert_eq!(baseline.reason, "Review available fixed work");
}

#[test]
fn newly_available_and_new_cases_have_no_baseline_yet() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    store_run(home, partial_samples());
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Review available fixed work"),
    )
    .unwrap();
    let baseline = read_baseline(home, "core", "main").unwrap();
    let samples = vec![
        measurement(),
        Sample {
            id: "gpu.frame".into(),
            metric: crate::test_support::metric("gpu-nanoseconds"),
            values: vec![100.0; 5],
            ..measurement()
        },
        Sample {
            id: "new.target.work".into(),
            ..measurement()
        },
    ];
    store_run(home, samples);
    let run: Run = read(&home.join("runs/core.json")).unwrap();
    for sample in &run.samples[1..] {
        assert_eq!(
            sample_verdict(sample, &run, &baseline, "main").unwrap(),
            Verdict::Inconclusive(format!(
                "no baseline yet for {} ({:?})",
                sample.id, sample.metric
            ))
        );
    }
    assert!(compare_all(home, "core", "source-inputs", "main", None).unwrap());
}

#[test]
fn replacing_a_partial_baseline_preserves_its_reason_and_other_namespaces() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    store_run(home, partial_samples());
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Initial partial inventory"),
    )
    .unwrap();
    let original = read_baseline(home, "core", "main").unwrap();
    let network_run: Run = read(&home.join("runs/core.json")).unwrap();
    write(&home.join("runs/network.json"), &network_run).unwrap();
    compare_all(
        home,
        "network",
        "source-inputs",
        "main",
        Some("Network reference"),
    )
    .unwrap();
    let network_path = home.join("baselines/network/main.json");
    let network_bytes = fs::read(&network_path).unwrap();

    store_run(home, vec![measurement()]);
    compare_all(
        home,
        "core",
        "source-inputs",
        "main",
        Some("Reviewed complete fixed work"),
    )
    .unwrap();
    let replaced = read_baseline(home, "core", "main").unwrap();
    assert_eq!(replaced.reason, "Reviewed complete fixed work");
    assert_eq!(
        replaced.history,
        vec![(original.recorded_at, "Initial partial inventory".into())]
    );
    assert!(replaced.run.absent.is_empty());
    assert_eq!(fs::read(network_path).unwrap(), network_bytes);
}

#[test]
fn partial_baselines_cannot_hide_an_absolute_breach_behind_noise() {
    let directory = tempfile::tempdir().unwrap();
    let home = directory.path();
    let mut samples = partial_samples();
    samples[2].values = vec![30_000_000_000.0];
    samples[2].absolute_limit = Some(5_000_000_000.0);
    samples[2].inconclusive = Some("busy host".into());
    store_run(home, samples);
    assert!(
        compare_all(
            home,
            "core",
            "source-inputs",
            "main",
            Some("An omission cannot bypass a limit")
        )
        .unwrap_err()
        .contains("absolute limit breached")
    );
    assert!(!home.join("baselines/core/main.json").exists());
}
