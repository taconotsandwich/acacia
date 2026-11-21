use super::*;

fn target() -> BenchmarkTarget {
    toml::from_str(
        r#"
id = "target"
sets = ["core"]
runner = "cargo-instructions"
package = "package"
bench = "bench"
samples = ["sample-core"]
cases = ["core.case"]
"#,
    )
    .unwrap()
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
fn busy_hosts_do_not_reclassify_workload_failures() {
    let options = BenchOptions::parse("run", vec![]).unwrap();
    assert_eq!(
        failure_reason(
            &target(),
            &options,
            Some("CPU pressure".into()),
            "incorrect PCM"
        ),
        None
    );
}

#[test]
fn missing_capabilities_are_reported_without_an_opt_in() {
    let mut target = target();
    target.capabilities = vec!["audio-output-device".into()];
    let options = BenchOptions::parse("run", vec![]).unwrap();
    assert_eq!(
        failure_reason(
            &target,
            &options,
            None,
            "ACACIA_BENCH_UNAVAILABLE:audio-output-device"
        ),
        Some("UNAVAILABLE audio-output-device".into())
    );
}

mod context;

#[test]
fn bounded_cases_require_the_exact_measurement_identity() {
    let mut target = target();
    let batch = Batch {
        samples: vec![sample("core.case.child", Metric::Instructions, 10.0)],
        context: BTreeMap::new(),
    };
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case".into(),
        metric: Metric::Instructions,
        minimum: None,
        maximum: Some(100.0),
    });
    assert!(validate(&target, &["core.case"], &batch).is_err());
}

#[test]
fn bounds_are_the_only_source_of_absolute_thresholds() {
    let mut target = target();
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case".into(),
        metric: Metric::Instructions,
        minimum: Some(10.0),
        maximum: Some(20.0),
    });
    let mut samples = vec![sample("core.case", Metric::Instructions, 15.0)];
    apply_limits(&target, &mut samples);
    assert_eq!(samples[0].minimum_limit, Some(10.0));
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

mod execution;
