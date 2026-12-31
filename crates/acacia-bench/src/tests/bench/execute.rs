use super::*;
#[test]
fn callgrind_reads_ir_column_and_accumulates_disjoint_regions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("callgrind.1.1"),
        "events: Dr Ir Dw\nsummary: 0 0 0\ntotals: 5 123 7\n",
    )
    .unwrap();
    fs::write(dir.path().join("callgrind.1.2"), "events: Ir\ntotals: 456\n").unwrap();
    fs::write(dir.path().join("stdout.txt"), "unrelated").unwrap();
    assert_eq!(instruction_total(dir.path()).unwrap(), 579);
}
#[test]
fn criterion_ran_a_case_only_when_it_says_so() {
    assert!(criterion_ran(
        b"Gnuplot not found\nTesting group/ecs.rows.100\nSuccess\n"
    ));
    assert!(!criterion_ran(b"Gnuplot not found\nSuccess: Testing none\n"));
    assert!(!criterion_ran(b""));
}
#[test]
fn malformed_or_overflowing_counts_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("callgrind.1"), "events: Dr\ntotals: 2\n").unwrap();
    assert!(instruction_total(dir.path()).is_err());
    fs::write(
        dir.path().join("callgrind.1"),
        format!("events: Ir\ntotals: {}\n", u64::MAX),
    )
    .unwrap();
    fs::write(dir.path().join("callgrind.2"), "events: Ir\ntotals: 1\n").unwrap();
    assert!(instruction_total(dir.path()).is_err());
}
#[test]
fn records_keep_units_and_reject_device_changes() {
    let mut batch = Batch::default();
    measurements(
        br#"{"case":"render","metric":"gpu-nanoseconds","value":23}
{"case":"render","metric":"bytes","value":512}
{"context":"adapter","value":"one"}
"#,
        &mut batch,
    )
    .unwrap();
    assert_eq!(batch.samples.len(), 2);
    assert_eq!(batch.context["adapter"], "one");
    assert!(measurements(br#"{"context":"adapter","value":"two"}"#, &mut batch).is_err());
    assert!(measurements(br#"{"case":"render","metric":"bytes","value":-1}"#, &mut batch).is_err());
}

#[test]
fn native_counter_aliases_do_not_change_other_targets_default_outputs() {
    let registry = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="counter"
sets=["fixture"]
runner="cargo-counter"
package="fixture"
bench="fixture"
cases=["counter.case"]
metric="count"
"#,
    )
    .unwrap();
    let mut target = registry.targets["counter"].clone();
    let extra = Metric::from("resident-bytes");
    target
        .metrics
        .insert(extra.clone(), target.metrics[&Metric::from("bytes")].clone());
    assert_eq!(
        counter_metric(
            &target,
            "counter.case.allocated_bytes",
            "bytes",
            &crate::test_support::metric("bytes")
        )
        .unwrap(),
        Metric::from("bytes")
    );
    target.required_outputs.push(acacia_bench::registry::Output {
        case: "counter.case.allocated_bytes".into(),
        metric: extra.resolve(&target.metrics).unwrap(),
    });
    assert_eq!(
        counter_metric(
            &target,
            "counter.case.allocated_bytes",
            "bytes",
            &crate::test_support::metric("bytes")
        )
        .unwrap(),
        extra
    );
    assert_eq!(
        counter_metric(
            &target,
            "counter.case.freed_bytes",
            "bytes",
            &crate::test_support::metric("bytes")
        )
        .unwrap(),
        Metric::from("bytes")
    );
}

#[test]
fn native_counters_use_their_case_prefix_metric_override() {
    let mut target = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="counter"
sets=["fixture"]
runner="cargo-counter"
package="fixture"
bench="fixture"
cases=["counter.case"]
metric="count"
"#,
    )
    .unwrap()
    .targets
    .remove("counter")
    .unwrap();
    let alias = Metric::from("allocation-events");
    target
        .metrics
        .insert(alias.clone(), target.metrics[&Metric::from("count")].clone());
    target
        .case_metrics
        .insert(target.cases[0].clone(), alias.resolve(&target.metrics).unwrap());
    assert_eq!(
        counter_metric(
            &target,
            "counter.case.churn.allocations",
            "count",
            &crate::test_support::metric("count")
        )
        .unwrap(),
        alias
    );
    assert_eq!(
        counter_metric(
            &target,
            "counter.case.churn.allocated_bytes",
            "bytes",
            &crate::test_support::metric("bytes")
        )
        .unwrap(),
        Metric::from("bytes")
    );
}

#[test]
fn native_counter_case_aliases_use_the_selected_metric_scale() {
    let mut target = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="counter"
sets=["fixture"]
runner="cargo-counter"
package="fixture"
bench="fixture"
cases=["counter.case"]
metric="count"
"#,
    )
    .unwrap()
    .targets
    .remove("counter")
    .unwrap();
    let alias = Metric::from("kilo-events");
    let mut definition = target.metrics[&Metric::from("count")].clone();
    definition.counter_fields.clear();
    definition.scale = 1000.0;
    target.metrics.insert(alias.clone(), definition);
    target
        .case_metrics
        .insert("counter.case".into(), alias.resolve(&target.metrics).unwrap());
    let mut batch = Batch::default();
    counters(
        &target,
        br#"{"case":"operation","size":1,"allocations":1000}"#,
        &mut batch,
    )
    .unwrap();
    assert_eq!(batch.samples.len(), 1);
    normalize(&target, &mut batch).unwrap();
    assert_eq!(batch.samples[0].metric, alias);
    assert_eq!(batch.samples[0].values, [1.0]);
}

#[test]
fn workload_written_values_use_the_same_metric_scale_as_counters() {
    let mut target = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="workload"
sets=["fixture"]
runner="command"
source="main.sh"
command=["sh", "{output}/main.sh"]
cases=["workload.case"]
metric="count"
"#,
    )
    .unwrap()
    .targets
    .remove("workload")
    .unwrap();
    let mut definition = target.metrics[&Metric::from("count")].clone();
    definition.scale = 1000.0;
    target.metrics.insert(Metric::from("count"), definition);
    let mut batch = Batch::default();
    measurements(br#"{"case":"workload.case","metric":"count","value":2000}"#, &mut batch).unwrap();
    normalize(&target, &mut batch).unwrap();
    assert_eq!(batch.samples[0].values, [2.0]);
}

#[test]
fn only_managed_callgrind_checks_file_backed_code_for_self_modification() {
    let registry = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="managed"
sets=["fixture"]
runner="dotnet-callgrind"
project="Fixture.csproj"
filter="*Fixture*"
cases=["managed.case"]
[[targets]]
id="native"
sets=["fixture"]
runner="cargo-instructions"
package="fixture"
bench="fixture"
cases=["native.case"]
"#,
    )
    .unwrap();
    let arguments = |id: &str| {
        callgrind(&registry.targets[id], Path::new("raw"), Path::new("program"))
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
    };
    let managed = arguments("managed");
    let check = managed
        .iter()
        .position(|arg| arg == "--smc-check=all")
        .expect("managed callgrind checks file-backed code");
    assert!(check < managed.iter().position(|arg| arg == "program").unwrap());
    assert!(!arguments("native").iter().any(|arg| arg.starts_with("--smc-check")));
}

#[test]
fn only_managed_callgrind_fixes_the_heap_range_of_the_collector() {
    let registry = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="managed"
sets=["fixture"]
runner="dotnet-callgrind"
project="Fixture.csproj"
filter="*Fixture*"
cases=["managed.case"]
[[targets]]
id="native"
sets=["fixture"]
runner="cargo-instructions"
package="fixture"
bench="fixture"
cases=["native.case"]
[[targets]]
id="host"
sets=["fixture"]
runner="cargo-callgrind"
package="fixture"
bench="host"
cases=["host.case"]
tools={"dotnet"=["--info"]}
"#,
    )
    .unwrap();
    let heap_range = |id: &str| {
        callgrind(&registry.targets[id], Path::new("raw"), Path::new("program"))
            .get_envs()
            .find(|(name, _)| *name == "DOTNET_GCRegionRange")
            .and_then(|(_, value)| value.map(|value| value.to_string_lossy().into_owned()))
    };
    let managed = heap_range("managed").expect("managed callgrind fixes the collector's heap range");
    assert_eq!(
        heap_range("host").as_ref(),
        Some(&managed),
        "a Rust program that hosts .NET"
    );
    let digits = managed
        .strip_prefix("0x")
        .expect("the runtime reads the range as hexadecimal");
    assert_eq!(u64::from_str_radix(digits, 16).unwrap(), 32 << 30);
    assert_eq!(heap_range("native"), None);
}

#[test]
fn callgrind_never_inherits_debuginfod_urls() {
    let registry = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="native"
sets=["fixture"]
runner="cargo-instructions"
package="fixture"
bench="fixture"
cases=["native.case"]
"#,
    )
    .unwrap();
    let command = callgrind(&registry.targets["native"], Path::new("raw"), Path::new("program"));
    assert!(
        command
            .get_envs()
            .any(|(name, value)| name == "DEBUGINFOD_URLS" && value.is_none()),
        "valgrind must run with DEBUGINFOD_URLS removed from its environment"
    );
}

#[test]
fn callgrind_gives_the_threads_of_a_program_turns() {
    let registry = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="native"
sets=["fixture"]
runner="cargo-instructions"
package="fixture"
bench="fixture"
cases=["native.case"]
"#,
    )
    .unwrap();
    let command = callgrind(&registry.targets["native"], Path::new("raw"), Path::new("program"));
    assert!(command.get_args().any(|argument| argument == "--fair-sched=yes"));
}

#[test]
fn reduce_time_observations_distinguishes_passing_values_from_minimum_breaches() {
    let metric = crate::test_support::metric("nanoseconds");
    let mut target = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="timed"
sets=["fixture"]
runner="command"
source="main.sh"
command=["sh", "{output}/main.sh"]
cases=["timed.case"]
metric="nanoseconds"
"#,
    )
    .unwrap()
    .targets
    .remove("timed")
    .unwrap();
    target.bounds.push(acacia_bench::registry::MetricBounds {
        case: "timed.case".into(),
        metric: metric.clone(),
        minimum: Some(10.0),
        maximum: None,
    });
    let sample = |values| super::super::metrics::Sample {
        id: "timed.case".into(),
        metric: metric.clone(),
        values,
        absolute_limit: None,
        minimum_limit: None,
        inconclusive: None,
        failed: None,
    };
    let mut passing = Batch {
        samples: vec![sample(vec![20.0, 40.0])],
        context: BTreeMap::new(),
    };
    reduce_time_observations(&target, &mut passing);
    assert_eq!(passing.samples[0].values, [30.0]);
    let mut breached = Batch {
        samples: vec![sample(vec![20.0, 5.0])],
        context: BTreeMap::new(),
    };
    reduce_time_observations(&target, &mut breached);
    assert_eq!(breached.samples[0].values, [5.0]);
}

#[test]
fn reduce_time_observations_distinguishes_passing_values_from_maximum_breaches() {
    let metric = crate::test_support::metric("nanoseconds");
    let mut target = crate::test_support::registry(
        r#"
sets=["fixture"]
[[targets]]
id="timed"
sets=["fixture"]
runner="command"
source="main.sh"
command=["sh", "{output}/main.sh"]
cases=["timed.case"]
metric="nanoseconds"
"#,
    )
    .unwrap()
    .targets
    .remove("timed")
    .unwrap();
    target.bounds.push(acacia_bench::registry::MetricBounds {
        case: "timed.case".into(),
        metric: metric.clone(),
        minimum: None,
        maximum: Some(10.0),
    });
    let sample = |values| super::super::metrics::Sample {
        id: "timed.case".into(),
        metric: metric.clone(),
        values,
        absolute_limit: None,
        minimum_limit: None,
        inconclusive: None,
        failed: None,
    };
    let mut passing = Batch {
        samples: vec![sample(vec![4.0, 8.0])],
        context: BTreeMap::new(),
    };
    reduce_time_observations(&target, &mut passing);
    assert_eq!(passing.samples[0].values, [6.0]);
    let mut breached = Batch {
        samples: vec![sample(vec![4.0, 15.0])],
        context: BTreeMap::new(),
    };
    reduce_time_observations(&target, &mut breached);
    assert_eq!(breached.samples[0].values, [15.0]);
    let mut all_breached = Batch {
        samples: vec![sample(vec![15.0, 20.0])],
        context: BTreeMap::new(),
    };
    reduce_time_observations(&target, &mut all_breached);
    assert_eq!(all_breached.samples[0].values, [15.0]);
}

#[test]
fn project_test_measurements_parse_native_and_managed_metrics_and_reject_failures() {
    let target = crate::test_support::registry(
        r#"
sets=["perf"]
[[targets]]
id="scene-perf"
sets=["perf"]
runner="project-test"
project="samples/sample-3d-minimal"
cases=["combat.steady-state"]
metric="bytes"
"#,
    )
    .unwrap()
    .targets
    .remove("scene-perf")
    .unwrap();

    let dir = tempfile::tempdir().unwrap();
    let results_path = dir.path().join("results.json");
    let results_json = serde_json::json!({
        "artifact_root": dir.path(),
        "results": [{
            "descriptor": { "id": "perf::steady_state" },
            "status": "passed",
            "failures": [],
            "measurements": [{
                "name": "combat.steady-state",
                "sample_frames": 100,
                "median_frame_ms": 4.25,
                "p95_frame_ms": 6.5,
                "allocations_per_frame": 2,
                "allocated_bytes_per_frame": 256,
                "managed_allocated_bytes_per_frame": 512,
                "peak_rss_growth_bytes": 4194304
            }]
        }]
    });
    fs::write(&results_path, serde_json::to_vec(&results_json).unwrap()).unwrap();
    let stdout = serde_json::to_vec(&serde_json::json!({
        "artifact_root": dir.path(),
        "results": []
    }))
    .unwrap();

    let report_bytes = read_project_test_report(&stdout).unwrap();
    let mut batch = Batch::default();
    project_test_measurements(&target, &report_bytes, &mut batch).unwrap();
    let by_id: BTreeMap<_, _> = batch
        .samples
        .iter()
        .map(|sample| (sample.id.as_str(), (sample.metric.as_str(), sample.values[0])))
        .collect();
    assert_eq!(
        by_id["perf.steady_state.combat.steady-state.frame_ms_median"],
        ("nanoseconds", 4_250_000.0)
    );
    assert_eq!(
        by_id["perf.steady_state.combat.steady-state.frame_ms_p95"],
        ("nanoseconds", 6_500_000.0)
    );
    assert_eq!(
        by_id["perf.steady_state.combat.steady-state.allocations_per_frame"],
        ("count", 2.0)
    );
    assert_eq!(
        by_id["perf.steady_state.combat.steady-state.allocated_bytes_per_frame"],
        ("bytes", 256.0)
    );
    assert_eq!(
        by_id["perf.steady_state.combat.steady-state.managed_allocated_bytes_per_frame"],
        ("bytes", 512.0)
    );
    assert_eq!(
        by_id["perf.steady_state.combat.steady-state.peak_rss_growth_bytes"],
        ("bytes", 4_194_304.0)
    );

    let budget_msg = "allocation budget exceeded: measured 12 allocations/frame > limit 0 over 60 frames";
    let failed_report = serde_json::to_vec(&serde_json::json!({
        "results": [{
            "descriptor": { "id": "perf::steady_state" },
            "status": "failed",
            "failures": [{ "message": budget_msg }],
            "measurements": []
        }]
    }))
    .unwrap();
    let error = project_test_measurements(&target, &failed_report, &mut Batch::default()).unwrap_err();
    assert!(error.contains("perf::steady_state"), "{error}");
    assert!(error.contains("allocation budget exceeded"), "{error}");

    let empty_report = serde_json::to_vec(&serde_json::json!({
        "results": [{
            "descriptor": { "id": "perf::steady_state" },
            "status": "passed",
            "failures": [],
            "measurements": []
        }]
    }))
    .unwrap();
    let error = project_test_measurements(&target, &empty_report, &mut Batch::default()).unwrap_err();
    assert!(error.contains("contained no measurements"), "{error}");
}

#[test]
fn project_test_measurements_scope_identical_measurement_names_by_test_id() {
    let target = crate::test_support::registry(
        r#"
sets=["perf"]
[[targets]]
id="scene-perf"
sets=["perf"]
runner="project-test"
project="samples/sample-3d-minimal"
cases=["perf.first.frame", "perf.second.frame"]
metric="count"
"#,
    )
    .unwrap()
    .targets
    .remove("scene-perf")
    .unwrap();
    let report = serde_json::to_vec(&serde_json::json!({
        "results": [
            {
                "descriptor": { "id": "perf::first" },
                "status": "passed",
                "failures": [],
                "measurements": [{
                    "name": "frame",
                    "sample_frames": 10,
                    "median_frame_ms": 2.0,
                    "p95_frame_ms": 3.0,
                    "allocations_per_frame": 1,
                    "allocated_bytes_per_frame": 64,
                    "peak_rss_growth_bytes": 0
                }]
            },
            {
                "descriptor": { "id": "perf::second" },
                "status": "passed",
                "failures": [],
                "measurements": [{
                    "name": "frame",
                    "sample_frames": 10,
                    "median_frame_ms": 4.0,
                    "p95_frame_ms": 5.0,
                    "allocations_per_frame": 7,
                    "allocated_bytes_per_frame": 512,
                    "peak_rss_growth_bytes": 4096
                }]
            }
        ]
    }))
    .unwrap();
    let mut batch = Batch::default();
    project_test_measurements(&target, &report, &mut batch).unwrap();
    let by_id: BTreeMap<_, _> = batch
        .samples
        .iter()
        .map(|sample| (sample.id.as_str(), sample.values.clone()))
        .collect();
    assert_eq!(by_id.get("perf.first.frame.allocations_per_frame"), Some(&vec![1.0]));
    assert_eq!(by_id.get("perf.second.frame.allocations_per_frame"), Some(&vec![7.0]));
    assert_eq!(
        by_id.get("perf.second.frame.peak_rss_growth_bytes"),
        Some(&vec![4096.0])
    );
}

#[test]
fn project_test_measurements_reject_duplicate_case_ids_and_name_both_sources() {
    let target = crate::test_support::registry(
        r#"
sets=["perf"]
[[targets]]
id="scene-perf"
sets=["perf"]
runner="project-test"
project="samples/sample-3d-minimal"
cases=["perf.window.frame"]
metric="count"
"#,
    )
    .unwrap()
    .targets
    .remove("scene-perf")
    .unwrap();

    let cross_language_collision = serde_json::to_vec(&serde_json::json!({
        "results": [
            {
                "descriptor": { "id": "Perf.Window" },
                "status": "passed",
                "failures": [],
                "measurements": [{
                    "name": "frame",
                    "sample_frames": 10,
                    "median_frame_ms": 2.0,
                    "p95_frame_ms": 3.0
                }]
            },
            {
                "descriptor": { "id": "perf::window" },
                "status": "passed",
                "failures": [],
                "measurements": [{
                    "name": "frame",
                    "sample_frames": 10,
                    "median_frame_ms": 4.0,
                    "p95_frame_ms": 5.0
                }]
            }
        ]
    }))
    .unwrap();
    let error = project_test_measurements(&target, &cross_language_collision, &mut Batch::default()).unwrap_err();
    assert!(error.contains("perf.window.frame"), "{error}");
    assert!(error.contains("Perf.Window"), "{error}");
    assert!(error.contains("perf::window"), "{error}");

    let same_test_duplicate = serde_json::to_vec(&serde_json::json!({
        "results": [{
            "descriptor": { "id": "perf::window" },
            "status": "passed",
            "failures": [],
            "measurements": [
                {
                    "name": "frame",
                    "sample_frames": 10,
                    "median_frame_ms": 2.0,
                    "p95_frame_ms": 3.0
                },
                {
                    "name": "frame",
                    "sample_frames": 10,
                    "median_frame_ms": 4.0,
                    "p95_frame_ms": 5.0
                }
            ]
        }]
    }))
    .unwrap();
    let error = project_test_measurements(&target, &same_test_duplicate, &mut Batch::default()).unwrap_err();
    assert!(error.contains("perf.window.frame"), "{error}");
    assert!(error.contains("#1") && error.contains("#2"), "{error}");
}
