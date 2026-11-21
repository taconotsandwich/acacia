use super::*;

#[test]
fn target_environment_contains_only_declared_samples() {
    let target = target();
    let available = BTreeMap::from([
        (
            "sample-core".to_string(),
            "/samples/sample-core".to_string(),
        ),
        (
            "sample-3d-minimal".to_string(),
            "/samples/sample-3d-minimal".to_string(),
        ),
    ]);
    let json = target_sample_json(&target, &available).unwrap();
    let values: BTreeMap<String, String> = serde_json::from_str(&json).unwrap();
    assert_eq!(
        values,
        BTreeMap::from([(
            "sample-core".to_string(),
            "/samples/sample-core".to_string()
        )])
    );
}

fn target() -> BenchmarkTarget {
    BenchmarkTarget {
        id: "target".to_string(),
        owner: "core".to_string(),
        runner: "cargo-criterion".to_string(),
        package: Some("package".to_string()),
        bench: Some("bench".to_string()),
        example: None,
        test: None,
        features: Vec::new(),
        project: None,
        filter: None,
        samples: vec!["sample-core".to_string()],
        capabilities: Vec::new(),
        cases: vec!["core.case".to_string()],
        limits: BTreeMap::new(),
        minimums: BTreeMap::new(),
        metric: Metric::Instructions,
        case_metrics: BTreeMap::new(),
        fixtures: vec![],
        prepare: false,
        quiet: false,
        bounds: vec![],
    }
}

fn program(name: &str) -> Program {
    Program {
        target: name.into(),
        executable: std::path::PathBuf::from(name),
        arguments: Vec::new(),
        environment: BTreeMap::new(),
    }
}

fn sample(id: &str, metric: Metric, value: f64) -> Sample {
    Sample {
        id: id.into(),
        metric,
        values: vec![value],
        absolute_limit: None,
        minimum_limit: None,
        inconclusive: None,
    }
}

#[test]
fn quiet_process_failures_remain_errors() {
    let options = BenchOptions::parse("run", vec![]).unwrap();
    let error = warmup(&program("candidate"), None, |_, _| Err("wrong PCM".into())).unwrap_err();
    assert_eq!(error, "wrong PCM");
    assert_eq!(failure_reason(&target(), &options, None, &error), None);
}

#[test]
fn noisy_candidate_warmup_does_not_start_the_reference() {
    let candidate = program("candidate");
    let reference = program("reference");
    let mut attempted = Vec::new();
    let error = warmup(&candidate, Some(&reference), |program, _| {
        attempted.push(program.target.clone());
        Err("callback deadline failed".into())
    })
    .unwrap_err();
    assert_eq!(attempted, ["candidate"]);
    let options = BenchOptions::parse("run", vec![]).unwrap();
    let reason = failure_reason(
        &target(),
        &options,
        Some("competing load appeared".into()),
        &error,
    )
    .unwrap();
    let (mut samples, mut references) = (Vec::new(), Vec::new());
    mark_unqualified(
        &target(),
        &["core.case"],
        &reason,
        &mut samples,
        Some(&mut references),
    );
    for result in [&samples, &references] {
        assert_eq!(result.len(), 1);
        assert!(result[0].values.is_empty());
        assert_eq!(
            result[0].inconclusive.as_deref(),
            Some("competing load appeared")
        );
    }
}

#[test]
fn noisy_reference_warmup_invalidates_both_sides_and_secondary_counters() {
    let candidate = program("candidate");
    let reference = program("reference");
    let mut attempted = Vec::new();
    let error = warmup(&candidate, Some(&reference), |program, _| {
        attempted.push(program.target.clone());
        if program.target == "reference" {
            Err("reference callback failed".into())
        } else {
            Ok(())
        }
    })
    .unwrap_err();
    assert_eq!(attempted, ["candidate", "reference"]);
    let options = BenchOptions::parse("run", vec![]).unwrap();
    let reason =
        failure_reason(&target(), &options, Some("host became busy".into()), &error).unwrap();
    let previous = vec![
        sample("core.case", Metric::Instructions, 100.0),
        sample("core.case", Metric::Bytes, 64.0),
        sample("core.case.deadline-misses", Metric::Count, 0.0),
        sample("another.case", Metric::Count, 7.0),
    ];
    let mut samples = previous.clone();
    let mut references = previous;
    mark_unqualified(
        &target(),
        &["core.case"],
        &reason,
        &mut samples,
        Some(&mut references),
    );
    for result in [&samples, &references] {
        assert_eq!(result.len(), 4);
        for sample in &result[..3] {
            assert_eq!(sample.inconclusive.as_deref(), Some("host became busy"));
            assert_eq!(sample.values.len(), 1, "raw earlier repeats are retained");
        }
        assert_eq!(result[3].inconclusive, None);
        assert_eq!(result[3].values, [7.0]);
    }
}

#[test]
fn a_noisy_failure_on_either_paired_side_invalidates_the_whole_pair() {
    let options = BenchOptions::parse("run", vec![]).unwrap();
    for side in ["candidate", "reference"] {
        let error = format!("{side} callback failed");
        let reason =
            failure_reason(&target(), &options, Some("CPU pressure".into()), &error).unwrap();
        let mut samples = vec![sample("core.case", Metric::Instructions, 100.0)];
        let mut references = vec![sample("core.case", Metric::Instructions, 90.0)];
        mark_unqualified(
            &target(),
            &["core.case"],
            &reason,
            &mut samples,
            Some(&mut references),
        );
        assert_eq!(samples[0].inconclusive, references[0].inconclusive);
        assert_eq!(samples[0].inconclusive.as_deref(), Some("CPU pressure"));
    }
}

#[test]
fn only_explicitly_allowed_missing_capabilities_override_quiet_errors() {
    let mut target = target();
    target.capabilities = vec!["audio-output-device".into()];
    let error = "ACACIA_BENCH_UNAVAILABLE:audio-output-device";
    let strict = BenchOptions::parse("run", vec![]).unwrap();
    assert_eq!(failure_reason(&target, &strict, None, error), None);
    let allowed = BenchOptions::parse(
        "run",
        vec!["--allow-unavailable".into(), "audio-output-device".into()],
    )
    .unwrap();
    assert_eq!(
        failure_reason(&target, &allowed, None, error),
        Some("UNAVAILABLE audio-output-device".into())
    );
    assert_eq!(failure_reason(&target, &allowed, None, "wrong PCM"), None);
}

mod context;

#[test]
fn bounded_cases_require_the_exact_measurement_identity() {
    let mut target = target();
    target.limits.insert("core.case".into(), 100.0);
    let batch = Batch {
        samples: vec![sample("core.case.child", Metric::Instructions, 10.0)],
        context: BTreeMap::new(),
    };
    assert!(validate(&target, &["core.case"], &batch).is_err());
    target.limits.clear();
    assert!(validate(&target, &["core.case"], &batch).is_ok());
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case".into(),
        metric: Metric::Instructions,
        minimum: None,
        maximum: Some(100.0),
    });
    assert!(validate(&target, &["core.case"], &batch).is_err());
}

#[test]
fn presence_only_bounds_preserve_primary_absolute_limits() {
    let mut target = target();
    target.limits.insert("core.case".into(), 20.0);
    target.minimums.insert("core.case".into(), 10.0);
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case".into(),
        metric: Metric::Instructions,
        minimum: None,
        maximum: None,
    });
    let mut samples = vec![sample("core.case", Metric::Instructions, 15.0)];
    apply_limits(&target, &mut samples);
    assert_eq!(samples[0].minimum_limit, Some(10.0));
    assert_eq!(samples[0].absolute_limit, Some(20.0));
    target.bounds[0].minimum = Some(12.0);
    apply_limits(&target, &mut samples);
    assert_eq!(samples[0].minimum_limit, Some(12.0));
    assert_eq!(samples[0].absolute_limit, Some(20.0));
}

#[test]
fn concurrent_report_order_does_not_change_a_repeat_identity() {
    let first = Batch {
        samples: vec![
            sample("parallel.a", Metric::Nanoseconds, 10.0),
            sample("parallel.b", Metric::Count, 2.0),
        ],
        context: BTreeMap::new(),
    };
    let mut reordered = Batch {
        samples: first.samples.clone(),
        context: BTreeMap::new(),
    };
    reordered.samples.reverse();
    assert_eq!(repeat_signature(&first), repeat_signature(&reordered));
    reordered.samples[0].values.push(3.0);
    assert_ne!(repeat_signature(&first), repeat_signature(&reordered));
}

#[test]
fn secondary_latency_on_a_counter_workload_requires_a_quiet_host() {
    let mut target = target();
    target.metric = Metric::Bytes;
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case.latency".into(),
        metric: Metric::Nanoseconds,
        minimum: None,
        maximum: Some(10.0),
    });
    assert!(needs_quiet(&target, &["core.case"]));
    assert!(!needs_quiet(&target, &["another.case"]));
}
