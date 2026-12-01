use super::*;

#[test]
fn steps_json_records_structured_fields_not_run_and_empty_runs() {
    let catalog = Catalog::new();
    let stopped_logs = catalog.root().join("stopped-logs");
    let stopped = catalog.run(&["check", "keep", "--log-dir", stopped_logs.to_str().unwrap()]);
    assert_exit(&stopped, 1);

    let data: Value = serde_json::from_str(&fs::read_to_string(stopped_logs.join("steps.json")).unwrap()).unwrap();
    assert_eq!(data["schema"], 1);
    assert_eq!(data["tiers"], json!(["keep"]));
    assert_eq!(data["exit_code"], 1);
    assert!(data["started_at"].as_f64().unwrap() > 0.0);
    assert!(data["finished_at"].as_f64().unwrap() >= data["started_at"].as_f64().unwrap());
    assert!(data["wall_seconds"].as_f64().unwrap() >= 0.0);
    assert_eq!(
        data["summary"],
        json!({
            "total": 2,
            "passed": 0,
            "failed": 1,
            "timed_out": 0,
            "unavailable": 0,
            "not_run": 1,
            "left_out": 0
        })
    );

    let steps = data["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["id"], "keep.first");
    assert_eq!(steps[0]["name"], "Fails before the next step");
    assert_eq!(steps[0]["tiers"], json!(["any", "keep"]));
    assert_eq!(steps[0]["kind"], Value::Null);
    assert_eq!(steps[0]["optional"], false);
    assert!(steps[0]["queued_at"].as_f64().is_some());
    assert!(steps[0]["started_at"].as_f64().is_some());
    assert!(steps[0]["finished_at"].as_f64().is_some());
    assert!(steps[0]["wall_seconds"].as_f64().unwrap() >= 0.0);
    assert_eq!(steps[0]["lock_wait_seconds"], 0);
    assert_eq!(steps[0]["probe_seconds"], 0);
    assert_eq!(steps[0]["outcome"], "failed");
    assert_eq!(steps[0]["exit_code"], 1);
    assert_eq!(steps[0]["tests_run"], Value::Null);
    assert_eq!(steps[0]["tests_failed"], Value::Null);
    assert_eq!(steps[0]["build_group"], Value::Null);

    assert_eq!(steps[1]["id"], "keep.second");
    assert_eq!(steps[1]["outcome"], "not-run");
    assert!(steps[1]["queued_at"].as_f64().is_some());
    assert_eq!(steps[1]["started_at"], Value::Null);
    assert_eq!(steps[1]["finished_at"], Value::Null);
    assert_eq!(steps[1]["wall_seconds"], Value::Null);
    assert_eq!(steps[1]["exit_code"], Value::Null);

    // No leftover temp files in log_dir.
    for entry in fs::read_dir(&stopped_logs).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(!name.starts_with(".steps.json."), "leftover temp file {name}");
    }

    // Empty run (all skipped) still writes valid steps.json.
    let empty_logs = catalog.root().join("empty-logs");
    let empty = catalog.run(&[
        "check",
        "all",
        "--skip-tier",
        "basic",
        "--skip-tier",
        "gap",
        "--log-dir",
        empty_logs.to_str().unwrap(),
    ]);
    assert_exit(&empty, 0);
    let empty_json: Value = serde_json::from_str(&fs::read_to_string(empty_logs.join("steps.json")).unwrap()).unwrap();
    assert_eq!(empty_json["summary"]["total"], 0);
    assert_eq!(empty_json["steps"], json!([]));
    assert_eq!(empty_json["build_groups"], json!([]));
}

#[test]
fn steps_json_records_test_counts_probes_timeouts_and_freed_bytes() {
    let catalog = Catalog::new();
    let empty_logs = catalog.root().join("runner-logs");
    let output = catalog.run(&[
        "check",
        "empty",
        "--keep-going",
        "--log-dir",
        empty_logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 1);
    let data: Value = serde_json::from_str(&fs::read_to_string(empty_logs.join("steps.json")).unwrap()).unwrap();
    let by_id = |id: &str| {
        data["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(by_id("empty.libtest-none")["tests_run"], 0);
    assert_eq!(by_id("empty.libtest-none")["tests_failed"], 0);
    assert_eq!(by_id("empty.libtest-some")["tests_run"], 2);
    assert_eq!(by_id("empty.libtest-some")["tests_failed"], 0);
    assert_eq!(by_id("empty.nextest-some")["tests_run"], 1);
    assert_eq!(by_id("empty.nextest-some")["tests_failed"], 0);
    assert_eq!(by_id("empty.dotnet-total")["tests_run"], 3);
    assert_eq!(by_id("empty.dotnet-total")["tests_failed"], 0);

    // Failing test commands still record tests_run and tests_failed.
    fs::write(
        catalog.root().join("justfile"),
        r#"mod probe

[group("failures")]
[metadata("id=failures.libtest", "timeout=30", "host=any", "kind=libtest")]
libtest:
    @echo 'test result: FAILED. 3 passed; 2 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s'
    @exit 101

[group("failures")]
[metadata("id=failures.nextest", "timeout=30", "host=any", "kind=nextest")]
nextest:
    @echo '     Summary [   0.020s] 5 tests run: 4 passed, 1 failed, 0 skipped'
    @exit 100

[group("failures")]
[metadata("id=failures.timeout", "timeout=1", "host=any")]
timeout:
    @sleep 10

[group("failures")]
[metadata("id=failures.probe", "timeout=30", "host=any", "probe=slow", "optional=true")]
probed:
    @true

[private]
[metadata("groups=g")]
groups:
    @echo '{"id":"failures.libtest","group":"B","list":["sh","list.sh"]}'
"#,
    )
    .unwrap();
    fs::write(
        catalog.root().join("probe/mod.just"),
        "slow:\n    @sleep 0.2\n    @echo no device\n    @exit 77\n",
    )
    .unwrap();
    fs::write(
        catalog.root().join("list.sh"),
        format!(
            "#!/bin/sh\n\
             jq -cn --arg f '{}/state/target/debug/deps/fake-01' \\\n\
             '{{reason:\"compiler-artifact\",profile:{{test:true}},filenames:[$f]}}'\n",
            catalog.root().display()
        ),
    )
    .unwrap();
    let deps_dir = catalog.root().join("state/target/debug/deps");
    fs::create_dir_all(&deps_dir).unwrap();
    fs::write(deps_dir.join("fake-01"), vec![b'x'; 256]).unwrap();

    let fail_logs = catalog.root().join("fail-logs");
    let out = catalog.run(&[
        "check",
        "failures",
        "--keep-going",
        "--log-dir",
        fail_logs.to_str().unwrap(),
    ]);
    assert_exit(&out, 1);
    let fail_json: Value = serde_json::from_str(&fs::read_to_string(fail_logs.join("steps.json")).unwrap()).unwrap();
    let fstep = |id: &str| {
        fail_json["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(fstep("failures.libtest")["tests_run"], 5);
    assert_eq!(fstep("failures.libtest")["tests_failed"], 2);
    assert_eq!(fstep("failures.libtest")["exit_code"], 101);
    assert_eq!(fstep("failures.nextest")["tests_run"], 5);
    assert_eq!(fstep("failures.nextest")["tests_failed"], 1);
    assert_eq!(fstep("failures.nextest")["exit_code"], 100);
    assert_eq!(fstep("failures.timeout")["outcome"], "timed-out");
    assert_eq!(fstep("failures.timeout")["exit_code"], Value::Null);
    assert_eq!(fstep("failures.probe")["outcome"], "unavailable");
    assert_eq!(fstep("failures.probe")["optional"], true);
    assert!(fstep("failures.probe")["probe_seconds"].as_f64().unwrap() > 0.0);
    assert_eq!(fail_json["build_groups"][0]["group"], "B");
    assert_eq!(fail_json["build_groups"][0]["freed_executables"], 1);
    assert_eq!(fail_json["build_groups"][0]["freed_bytes"], 256);
}
