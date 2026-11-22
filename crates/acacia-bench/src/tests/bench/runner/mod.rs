use super::*;

fn target() -> BenchmarkTarget {
    crate::test_support::registry(
        r#"
schema_version = 1
sets = ["core"]
[[targets]]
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
    .targets
    .into_values()
    .next()
    .unwrap()
}

fn program(name: &str) -> Program {
    Program {
        target: name.into(),
        executable: std::path::PathBuf::from(name),
        arguments: Vec::new(),
        environment: BTreeMap::new(),
        working_directory: std::env::temp_dir(),
    }
}

fn sample(id: &str, metric: Metric, value: f64) -> Sample {
    Sample {
        id: id.into(),
        metric: metric.clone(),
        values: vec![value],
        absolute_limit: None,
        minimum_limit: None,
        inconclusive: None,
        failed: None,
    }
}

#[test]
fn workload_failures_override_noisy_relative_measurements() {
    let target = target();
    let case = &target.cases[0];
    let mut value = sample(case, target.metric.clone(), 10.0);
    value.inconclusive = Some("busy host".into());
    let baseline = value.clone();
    let mut samples = vec![value];
    mark_failed(&target, &[case], "incorrect PCM", &mut samples);
    assert_eq!(samples[0].failed.as_deref(), Some("incorrect PCM"));
    assert_eq!(samples[0].values, [10.0]);
    assert_eq!(
        super::super::metrics::absolute(&samples[0]).unwrap(),
        Some(super::super::metrics::Verdict::Failed(
            "incorrect PCM".into()
        ))
    );
    assert_eq!(
        super::super::metrics::compare(&baseline, &samples[0]).unwrap(),
        super::super::metrics::Verdict::Failed("incorrect PCM".into())
    );
}

#[test]
fn a_failed_case_preserves_other_cases() {
    let mut target = target();
    target.cases.push("core.other".into());
    let mut samples = target
        .cases
        .iter()
        .map(|case| sample(case, target.metric.clone(), 10.0))
        .collect::<Vec<_>>();
    mark_failed(&target, &[&target.cases[0]], "incorrect PCM", &mut samples);
    assert!(samples[0].failed.is_some());
    assert!(samples[1].failed.is_none());
    assert_eq!(samples[1].values, [10.0]);
}

#[test]
fn runtime_capability_errors_are_failures_after_preflight() {
    let target = target();
    let reason = "ACACIA_BENCH_UNAVAILABLE:audio-output-device";
    let mut samples = Vec::new();
    mark_failed(&target, &[&target.cases[0]], reason, &mut samples);
    assert_eq!(samples[0].failed.as_deref(), Some(reason));
    assert!(samples[0].inconclusive.is_none());
}

mod context;

#[test]
fn bounded_cases_require_the_exact_measurement_identity() {
    let mut target = target();
    let batch = Batch {
        samples: vec![sample(
            "core.case.child",
            crate::test_support::metric("instructions"),
            10.0,
        )],
        context: BTreeMap::new(),
    };
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case".into(),
        metric: crate::test_support::metric("instructions"),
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
        metric: crate::test_support::metric("instructions"),
        minimum: Some(10.0),
        maximum: Some(20.0),
    });
    let mut samples = vec![sample(
        "core.case",
        crate::test_support::metric("instructions"),
        15.0,
    )];
    apply_limits(&target, &mut samples);
    assert_eq!(samples[0].minimum_limit, Some(10.0));
    assert_eq!(samples[0].absolute_limit, Some(20.0));
}

#[test]
fn concurrent_report_order_does_not_change_a_repeat_identity() {
    let first = Batch {
        samples: vec![
            sample(
                "parallel.a",
                crate::test_support::metric("nanoseconds"),
                10.0,
            ),
            sample("parallel.b", crate::test_support::metric("count"), 2.0),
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
    target.metric = crate::test_support::metric("bytes");
    target.bounds.push(super::super::registry::MetricBounds {
        case: "core.case.latency".into(),
        metric: crate::test_support::metric("nanoseconds"),
        minimum: None,
        maximum: Some(10.0),
    });
    assert!(needs_quiet(&target, &["core.case"]));
    assert!(!needs_quiet(&target, &["another.case"]));
}

mod execution;

#[test]
fn required_secondary_timing_is_prepared_before_measurement() {
    let mut target = target();
    target.runner = Runner::CargoExample;
    target.metric = crate::test_support::metric("bytes");
    target
        .required_outputs
        .push(acacia_bench::registry::Output {
            case: target.cases[0].clone(),
            metric: crate::test_support::metric("nanoseconds"),
        });
    assert!(needs_quiet(&target, &[&target.cases[0]]));
}

#[test]
fn undeclared_timing_cannot_use_an_unprepared_quiet_session() {
    let mut target = target();
    target.runner = Runner::CargoExample;
    target.metric = crate::test_support::metric("bytes");
    let batch = Batch {
        samples: vec![sample(
            &target.cases[0],
            crate::test_support::metric("nanoseconds"),
            10.0,
        )],
        context: BTreeMap::new(),
    };
    let declared = needs_quiet(&target, &[&target.cases[0]]);
    assert!(!declared);
    assert!(
        timing_reason(&target, declared, &batch, None, &mut None)
            .unwrap()
            .contains("not declared")
    );
    target.timing_source = acacia_bench::registry::TimingSource::Workload;
    assert!(timing_reason(&target, declared, &batch, None, &mut None).is_none());
}
