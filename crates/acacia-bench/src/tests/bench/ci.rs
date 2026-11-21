use super::*;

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
    assert_eq!(sample.metric, Metric::Nanoseconds);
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
