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
