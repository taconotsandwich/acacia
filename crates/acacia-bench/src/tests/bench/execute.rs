use super::*;
#[test]
fn callgrind_reads_ir_column_and_accumulates_disjoint_regions() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("callgrind.1.1"),
        "events: Dr Ir Dw\nsummary: 0 0 0\ntotals: 5 123 7\n",
    )
    .unwrap();
    fs::write(
        dir.path().join("callgrind.1.2"),
        "events: Ir\ntotals: 456\n",
    )
    .unwrap();
    fs::write(dir.path().join("stdout.txt"), "unrelated").unwrap();
    assert_eq!(instruction_total(dir.path()).unwrap(), 579);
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
    assert!(
        measurements(
            br#"{"case":"render","metric":"bytes","value":-1}"#,
            &mut batch
        )
        .is_err()
    );
}

#[test]
fn native_counter_aliases_do_not_change_other_targets_default_outputs() {
    let registry = crate::test_support::registry(
        r#"
schema_version=1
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
        .insert(extra.clone(), target.metrics[&Metric::Bytes].clone());
    assert_eq!(
        counter_metric(&target, "counter.case.allocated_bytes", "bytes").unwrap(),
        Metric::Bytes
    );
    target
        .required_outputs
        .push(acacia_bench::registry::Output {
            case: "counter.case.allocated_bytes".into(),
            metric: extra.resolve(&target.metrics).unwrap(),
        });
    assert_eq!(
        counter_metric(&target, "counter.case.allocated_bytes", "bytes").unwrap(),
        extra
    );
    assert_eq!(
        counter_metric(&target, "counter.case.freed_bytes", "bytes").unwrap(),
        Metric::Bytes
    );
}

#[test]
fn native_counters_use_their_case_prefix_metric_override() {
    let mut target = crate::test_support::registry(
        r#"
schema_version=1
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
        .insert(alias.clone(), target.metrics[&Metric::Count].clone());
    target.case_metrics.insert(
        target.cases[0].clone(),
        alias.resolve(&target.metrics).unwrap(),
    );
    assert_eq!(
        counter_metric(&target, "counter.case.churn.allocations", "count").unwrap(),
        alias
    );
    assert_eq!(
        counter_metric(&target, "counter.case.churn.allocated_bytes", "bytes").unwrap(),
        Metric::Bytes
    );
}
