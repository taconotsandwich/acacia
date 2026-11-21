use super::*;

#[test]
fn workload_cases_accept_arbitrary_ids_and_reject_unknown_or_empty_fields() {
    let cases = parse_cases(
        r#"{"arbitrarily-renamed":{"backend":"container","cache":"shared-cache-worker"}}"#,
    )
    .unwrap();
    assert_eq!(cases["arbitrarily-renamed"].cache, "shared-cache-worker");
    for text in [
        r#"{}"#,
        r#"{"work":{"backend":"container","cache":"cold-worker","typo":true}}"#,
        r#"{"work":{"backend":"","cache":"cold-worker"}}"#,
    ] {
        assert!(parse_cases(text).is_err());
    }
}

#[test]
fn generic_protocol_preserves_unavailable_measurements_noise_and_context() {
    let temporary = tempfile::tempdir().unwrap();
    let output = temporary.path().join("measurements.jsonl");
    let mut batch = inconclusive(&["unavailable.case"], "reservation unavailable");
    batch.samples.push(Sample {
        id: "measured.case".into(),
        metric: "nanoseconds",
        values: vec![1234.0],
        inconclusive: Some("external activity".into()),
        failed: None,
    });
    batch.context.insert("worker.boot-id".into(), "boot".into());
    emit(&output, &batch).unwrap();
    let rows: Vec<Value> = fs::read_to_string(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["case"], "unavailable.case");
    assert!(rows[0]["value"].is_null());
    assert!(
        rows[0]["inconclusive"]
            .as_str()
            .unwrap()
            .contains("reservation")
    );
    assert_eq!(rows[1]["metric"], "nanoseconds");
    assert_eq!(rows[1]["value"], 1234.0);
    assert_eq!(rows[1]["inconclusive"], "external activity");
    assert_eq!(rows[2]["context"], "worker.boot-id");
    assert_eq!(rows[2]["value"], "boot");
}

fn telemetry() -> Value {
    serde_json::json!({"boot_id":"12345678-1234-1234-1234-123456789abc","cpus":8,"load_1m":0.25,"cpu_pressure_avg10":0.0,"clk_tck":100,"busy_ticks":1000,"uptime_seconds":100.0})
}

#[test]
fn previous_workers_load_averages_require_actual_interval_cpu_qualification() {
    assert_eq!(quiet_reason(&telemetry(), 8.0), None);
    let mut preceding_worker = telemetry();
    preceding_worker["load_1m"] = 8.0.into();
    preceding_worker["cpu_pressure_avg10"] = 30.0.into();
    assert_eq!(quiet_reason(&preceding_worker, 8.0), None);
}

#[test]
fn unreadable_or_invalid_remote_telemetry_cannot_qualify_a_result() {
    for field in [
        "boot_id",
        "cpus",
        "load_1m",
        "cpu_pressure_avg10",
        "clk_tck",
        "busy_ticks",
        "uptime_seconds",
    ] {
        let mut missing = telemetry();
        missing[field] = Value::Null;
        assert!(quiet_reason(&missing, 8.0).is_some());
    }
    assert!(quiet_reason(&telemetry(), 0.0).is_some());
    assert!(quiet_reason(&telemetry(), 9.0).is_some());
}

#[test]
fn unavailable_worker_evidence_has_no_passing_measurement() {
    let batch = inconclusive(&["ci.backend.container.cold-worker"], "no reservation");
    assert_eq!(batch.samples.len(), 1);
    let sample = &batch.samples[0];
    assert!(sample.values.is_empty());
    assert!(
        sample
            .inconclusive
            .as_ref()
            .unwrap()
            .contains("no reservation")
    );
    assert_eq!(sample.metric, "nanoseconds");
}

#[test]
fn dropping_a_reservation_releases_its_lock_and_only_its_own_marker() {
    for matches in [true, false] {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("benchmark-reservation.json");
        fs::write(
            &path,
            serde_json::to_vec(&serde_json::json!({"token":if matches {"mine"} else {"other"}}))
                .unwrap(),
        )
        .unwrap();
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.path().join(".benchmark.lock"))
            .unwrap();
        let reservation = Reservation {
            state: directory.path().into(),
            token: "mine".into(),
            _lock: FileLock::try_lock(file).unwrap(),
        };
        drop(reservation);
        assert_eq!(path.exists(), !matches);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(directory.path().join(".benchmark.lock"))
            .unwrap();
        assert!(FileLock::try_lock(file).is_ok());
    }
}

#[cfg(unix)]
#[test]
fn reserved_ci_workloads_execute_even_with_invalid_or_missing_telemetry() {
    use std::process::{Command, Stdio};
    let Ok(mode) = std::env::var("ACACIA_CI_TELEMETRY_TEST") else {
        for mode in ["invalid", "missing"] {
            let output = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::reserved_ci_workloads_execute_even_with_invalid_or_missing_telemetry",
                ])
                .env("ACACIA_CI_TELEMETRY_TEST", mode)
                .env(
                    "ACACIA_BENCH_CI_RESERVATION",
                    "Exercise reserved local fixture workers",
                )
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
        return;
    };
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let recipes = root.join("controller/.config/just/ci");
    std::fs::create_dir_all(&recipes).unwrap();
    let telemetry = if mode == "invalid" {
        "printf '%s\\n' '{\"boot_id\":\"fixture-boot\",\"cpus\":1,\"load_1m\":9,\"cpu_pressure_avg10\":90}'"
    } else {
        "exit 7"
    };
    std::fs::write(
        recipes.join("mod.just"),
        format!(
            r#"
_benchmark-reserve directory token reason:
    @printf '%s\n' '{{"available":true}}'
_benchmark-telemetry directory backend:
    @{telemetry}
_benchmark-execute directory id token backend cache:
    @printf '%s\n' '{{"elapsed_nanoseconds":1234,"worker_runs":[]}}'
_benchmark-verify-reservation directory token:
    @printf '%s\n' '{{"available":true}}'
"#
        ),
    )
    .unwrap();
    let prepared = root.join("ci.json");
    std::fs::write(
        &prepared,
        serde_json::to_vec(&serde_json::json!({"schema":1,"ci_state":root,"spec":{"cpus":1}}))
            .unwrap(),
    )
    .unwrap();
    let cases = std::collections::BTreeMap::from([(
        "ci.fixture.case".into(),
        CiCase {
            backend: "container".into(),
            cache: "cold-worker".into(),
        },
    )]);
    let batch = super::collect(&prepared, &cases, None, &root.join("raw")).unwrap();
    assert_eq!(batch.samples.len(), 1);
    assert_eq!(batch.samples[0].values, [1234.0]);
    assert!(batch.samples[0].inconclusive.is_some());
}

#[cfg(unix)]
#[test]
fn a_failed_ci_case_preserves_finished_cases_and_attempts_remaining_cases() {
    if std::env::var_os("ACACIA_CI_PARTIAL_TEST").is_none() {
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::a_failed_ci_case_preserves_finished_cases_and_attempts_remaining_cases",
            ])
            .env("ACACIA_CI_PARTIAL_TEST", "child")
            .env(
                "ACACIA_BENCH_CI_RESERVATION",
                "Exercise partial CI workload publication",
            )
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path();
    let recipes = root.join("controller/.config/just/ci");
    fs::create_dir_all(&recipes).unwrap();
    fs::write(
        recipes.join("mod.just"),
        r#"
_benchmark-reserve directory token reason:
    @printf '%s\n' '{"available":true}'
_benchmark-telemetry directory backend:
    @exit 7
_benchmark-execute directory id token backend cache:
    @printf '%s\n' '{{id}}' >> '{{directory}}/attempted.txt'
    @if [ '{{id}}' = 'b.failure' ]; then printf '%s\n' 'deliberate case failure' >&2; exit 8; fi
    @printf '%s\n' '{"elapsed_nanoseconds":1234,"worker_runs":[]}'
_benchmark-verify-reservation directory token:
    @printf '%s\n' '{"available":true}'
"#,
    )
    .unwrap();
    let prepared = root.join("ci.json");
    fs::write(
        &prepared,
        serde_json::to_vec(&serde_json::json!({"schema":1,"ci_state":root,"spec":{"cpus":1}}))
            .unwrap(),
    )
    .unwrap();
    let cases = parse_cases(r#"{"a.success":{"backend":"container","cache":"cold-worker"},"b.failure":{"backend":"container","cache":"cold-worker"},"c.success":{"backend":"container","cache":"cold-worker"}}"#).unwrap();
    let batch = collect(&prepared, &cases, None, &root.join("raw")).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("attempted.txt"))
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        cases.keys().map(String::as_str).collect::<Vec<_>>()
    );
    assert_eq!(batch.samples.len(), cases.len());
    for sample in &batch.samples {
        if sample.id == "b.failure" {
            assert!(sample.values.is_empty());
            assert!(
                sample
                    .failed
                    .as_ref()
                    .unwrap()
                    .contains("deliberate case failure")
            );
            assert!(sample.inconclusive.is_none());
        } else {
            assert_eq!(sample.values, [1234.0]);
            assert!(sample.failed.is_none());
        }
    }
    let output = root.join("measurements.jsonl");
    emit(&output, &batch).unwrap();
    let rows = fs::read_to_string(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|row| row.get("case").is_some())
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), cases.len());
    assert_eq!(rows[0]["value"], 1234.0);
    assert!(rows[1]["value"].is_null());
    assert!(
        rows[1]["failed"]
            .as_str()
            .unwrap()
            .contains("deliberate case failure")
    );
    assert_eq!(rows[2]["value"], 1234.0);
}
