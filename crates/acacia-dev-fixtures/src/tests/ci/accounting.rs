use super::*;
use serde_json::json;

const BOOT: &str = "12345678-1234-1234-1234-123456789abc";
const COLD: &str = "cold-worker";
const SHARED: &str = "shared-cache-worker";

fn metadata() -> Value {
    json!({"resource_ratio":"2:1","spec":{
        "cpus":8,
        "memory_mib":4096,
        "source":{"mode":"commit","sha256":"f".repeat(64)},
        "image":format!("worker@sha256:{}", "a".repeat(64))
    }})
}

fn telemetry(ticks: u64, uptime: f64) -> Value {
    json!({
        "boot_id":BOOT,"cpus":8,"load_1m":8.0,"cpu_pressure_avg10":25.0,
        "busy_ticks":ticks,"clk_tck":100,"uptime_seconds":uptime
    })
}

fn worker(run: &str, usage_usec: u64) -> Value {
    let spec = metadata();
    let contract = "c".repeat(64);
    json!({
        "run":run,"input_sha256":contract,
        "result":{
            "schema":1,"id":run,"input_sha256":contract,"source":spec["spec"]["source"],
            "image":spec["spec"]["image"],"terminal":true,"outcome":"passed",
            "evidence_errors":[],
            "attempts":[{
                "schema":1,"run":run,"input_sha256":contract,"source":spec["spec"]["source"],
                "image":spec["spec"]["image"],"outcome":"passed","attempt":"retained-attempt",
                "cpu_accounting":{
                    "boot_id":BOOT,"usage_usec":usage_usec,"quota_usec":800000,
                    "period_usec":100000,"memory_max_bytes":4294967296_u64,"jobs":8
                }
            }]
        }
    })
}

fn measured() -> Value {
    json!({"elapsed_nanoseconds":10_000_000_000_u64,
        "worker_runs":[worker("measured",80_000_000)]})
}

fn reason(measured: &Value) -> Option<String> {
    measurement_reason(
        &telemetry(100000, 1000.0),
        &telemetry(108000, 1010.0),
        measured,
        &metadata(),
        COLD,
    )
}

#[test]
fn intended_eight_job_cpu_work_and_its_load_average_are_not_foreign_activity() {
    assert_eq!(reason(&measured()), None);
    let mut controlled_overhead = measured();
    controlled_overhead["worker_runs"][0]["result"]["attempts"][0]["cpu_accounting"]["usage_usec"] =
        json!(79_000_000);
    assert_eq!(reason(&controlled_overhead), None);
}

#[test]
fn sustained_foreign_cpu_activity_is_inconclusive() {
    let mut contended = measured();
    contended["worker_runs"][0]["result"]["attempts"][0]["cpu_accounting"]["usage_usec"] =
        json!(60_000_000);
    assert!(
        reason(&contended)
            .unwrap()
            .contains("external CPU activity")
    );
}

#[test]
fn every_pre_and_post_telemetry_field_is_required() {
    for field in [
        "boot_id",
        "cpus",
        "load_1m",
        "cpu_pressure_avg10",
        "busy_ticks",
        "clk_tck",
        "uptime_seconds",
    ] {
        for before_missing in [false, true] {
            let mut before = telemetry(100000, 1000.0);
            let mut after = telemetry(108000, 1010.0);
            if before_missing {
                before[field] = Value::Null;
            } else {
                after[field] = Value::Null;
            }
            assert!(
                measurement_reason(&before, &after, &measured(), &metadata(), COLD).is_some(),
                "missing {field}; before={before_missing}"
            );
        }
    }
}

#[test]
fn host_identity_clock_and_counters_must_remain_consistent() {
    for (field, value) in [
        ("boot_id", json!("12345678-1234-1234-1234-123456789abd")),
        ("cpus", json!(16)),
        ("clk_tck", json!(1000)),
        ("busy_ticks", json!(99999)),
        ("busy_ticks", json!(1000000)),
        ("uptime_seconds", json!(999.0)),
        ("cpu_pressure_avg10", json!(101.0)),
    ] {
        let before = telemetry(100000, 1000.0);
        let mut after = telemetry(108000, 1010.0);
        after[field] = value;
        assert!(
            measurement_reason(&before, &after, &measured(), &metadata(), COLD).is_some(),
            "invalid post {field}"
        );
    }
}

#[test]
fn missing_or_invalid_cgroup_usage_quota_memory_and_job_counts_are_inconclusive() {
    for (field, value) in [
        ("usage_usec", Value::Null),
        ("usage_usec", json!(100_000_000)),
        ("usage_usec", json!(-1)),
        ("quota_usec", json!(0)),
        ("quota_usec", json!(900000)),
        ("period_usec", json!(0)),
        ("jobs", json!(9)),
        ("memory_max_bytes", json!(8589934592_u64)),
        ("boot_id", json!("foreign")),
    ] {
        let mut invalid = measured();
        invalid["worker_runs"][0]["result"]["attempts"][0]["cpu_accounting"][field] = value;
        assert!(reason(&invalid).is_some(), "invalid worker {field}");
    }
    let mut missing = measured();
    missing["worker_runs"][0]["result"]["attempts"][0]["cpu_accounting"] = Value::Null;
    assert!(reason(&missing).is_some());
}

#[test]
fn receipts_must_bind_the_actual_run_contract_source_image_and_attempt() {
    for (field, value) in [
        ("schema", Value::Null),
        ("id", json!("foreign-worker")),
        ("input_sha256", json!("d".repeat(64))),
        ("source", json!({"sha256":"foreign"})),
        ("image", json!("foreign-image")),
        ("terminal", json!(false)),
        ("outcome", json!("failed")),
        ("evidence_errors", json!(["missing output"])),
        ("attempts", json!([])),
    ] {
        let mut foreign = measured();
        foreign["worker_runs"][0]["result"][field] = value;
        assert!(reason(&foreign).is_some(), "foreign result {field}");
    }
    for field in [
        "schema",
        "run",
        "input_sha256",
        "source",
        "image",
        "outcome",
        "attempt",
    ] {
        let mut foreign = measured();
        foreign["worker_runs"][0]["result"]["attempts"][0][field] = Value::Null;
        assert!(reason(&foreign).is_some(), "missing attempt {field}");
    }
}

#[test]
fn shared_cache_subtracts_both_warmup_and_measured_worker_usage() {
    let before = telemetry(100000, 1000.0);
    let after = telemetry(108000, 1010.0);
    let mut shared = json!({"elapsed_nanoseconds":5_000_000_000_u64,
        "worker_runs":[worker("warmup",40_000_000),worker("measured",40_000_000)]});
    assert_eq!(
        measurement_reason(&before, &after, &shared, &metadata(), SHARED),
        None
    );
    shared["worker_runs"].as_array_mut().unwrap().remove(0);
    assert!(measurement_reason(&before, &after, &shared, &metadata(), SHARED).is_some());
    shared["worker_runs"] = json!([worker("same", 40_000_000), worker("same", 40_000_000)]);
    assert!(measurement_reason(&before, &after, &shared, &metadata(), SHARED).is_some());
}

#[test]
fn missing_or_out_of_interval_elapsed_data_cannot_qualify_measurements() {
    for value in [Value::Null, json!(0), json!(12_000_000_000_u64)] {
        let mut invalid = measured();
        invalid["elapsed_nanoseconds"] = value;
        assert!(reason(&invalid).is_some());
    }
}

#[test]
fn all_resource_ratios_qualify_only_matching_worker_receipts() {
    for (ratio, memory) in [("1:2", 16384_u64), ("1:1", 8192), ("2:1", 4096)] {
        let mut metadata = metadata();
        metadata["resource_ratio"] = json!(ratio);
        metadata["spec"]["memory_mib"] = json!(memory);
        let mut measured = measured();
        measured["worker_runs"][0]["result"]["attempts"][0]["cpu_accounting"]["memory_max_bytes"] =
            json!(memory * 1024 * 1024);
        assert_eq!(
            measurement_reason(
                &telemetry(100000, 1000.0),
                &telemetry(108000, 1010.0),
                &measured,
                &metadata,
                COLD
            ),
            None
        );
        metadata["spec"]["memory_mib"] = json!(memory + 1);
        assert!(
            measurement_reason(
                &telemetry(100000, 1000.0),
                &telemetry(108000, 1010.0),
                &measured,
                &metadata,
                COLD
            )
            .is_some()
        );
    }
}

#[test]
fn worker_receipt_count_comes_from_cache_mode_instead_of_case_names() {
    let before = telemetry(100000, 1000.0);
    let after = telemetry(108000, 1010.0);
    assert_eq!(
        measurement_reason(&before, &after, &measured(), &metadata(), COLD),
        None
    );
    assert!(measurement_reason(&before, &after, &measured(), &metadata(), SHARED).is_some());
    assert!(
        measurement_reason(&before, &after, &measured(), &metadata(), "typo")
            .unwrap()
            .contains("unknown CI worker cache mode")
    );
}
