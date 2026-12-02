use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{
    ProcessContainment, TRACE_EPOCH_NS_ENV, TRACE_OUT_ENV, TraceConfig, init_process_tracing, propagate_trace_env,
    run_captured,
};
use serde_json::Value;

const HELPER_ROLE_ENV: &str = "ACACIA_TRACE_TEST_ROLE";
const HELPER_TRACE_OUT_ENV: &str = "ACACIA_TRACE_TEST_OUT";

#[test]
#[ignore = "subprocess helper"]
fn multi_process_trace_helper() {
    let role = std::env::var(HELPER_ROLE_ENV).expect("helper role env");
    match role.as_str() {
        "root" => {
            let trace_out = PathBuf::from(std::env::var_os(HELPER_TRACE_OUT_ENV).expect("trace out"));
            let guard = init_process_tracing(TraceConfig::new(Some(trace_out)))
                .expect("init root tracing")
                .expect("trace guard");
            {
                let _root_span = tracing::info_span!(target: "acacia::trace_test", "root_process").entered();
                let mut child_cmd = Command::new(std::env::current_exe().unwrap());
                child_cmd
                    .args([
                        "--exact",
                        "trace::multi_process_trace_helper",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env(HELPER_ROLE_ENV, "child_containment");
                propagate_trace_env(&mut child_cmd);
                let (mut child, _containment) =
                    ProcessContainment::spawn(&mut child_cmd).expect("spawn child via containment");
                assert!(child.wait().unwrap().success());

                let mut captured_cmd = Command::new(std::env::current_exe().unwrap());
                captured_cmd
                    .args([
                        "--exact",
                        "trace::multi_process_trace_helper",
                        "--ignored",
                        "--nocapture",
                    ])
                    .env(HELPER_ROLE_ENV, "child_captured");
                propagate_trace_env(&mut captured_cmd);
                let output = run_captured(
                    &mut captured_cmd,
                    "captured child",
                    Some(Instant::now() + Duration::from_secs(10)),
                    &|| false,
                )
                .expect("run_captured child");
                assert!(output.status.success());
            }
            guard.finalize().expect("finalize trace");
        }
        "child_containment" => {
            assert!(std::env::var_os(TRACE_OUT_ENV).is_some(), "ACACIA_TRACE_OUT propagated");
            assert!(
                std::env::var_os(TRACE_EPOCH_NS_ENV).is_some(),
                "ACACIA_TRACE_EPOCH_NS propagated"
            );
            let _guard = init_process_tracing(TraceConfig::default())
                .expect("init child tracing")
                .expect("child trace guard");
            let _span = tracing::info_span!(target: "acacia::trace_test", "child_containment_span").entered();
            thread::sleep(Duration::from_millis(2));
        }
        "child_captured" => {
            let _guard = init_process_tracing(TraceConfig::default())
                .expect("init captured child tracing")
                .expect("captured child guard");
            let _span = tracing::info_span!(target: "acacia::trace_test", "child_captured_span").entered();
            thread::sleep(Duration::from_millis(2));
        }
        other => panic!("unexpected role: {other}"),
    }
}

#[test]
fn multi_process_trace_merges_root_and_supervised_children() {
    let dir = tempfile::tempdir().unwrap();
    let trace_out = dir.path().join("merged.trace.json");

    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "trace::multi_process_trace_helper",
            "--ignored",
            "--nocapture",
        ])
        .env(HELPER_ROLE_ENV, "root")
        .env(HELPER_TRACE_OUT_ENV, &trace_out)
        .env_remove(TRACE_OUT_ENV)
        .env_remove(TRACE_EPOCH_NS_ENV)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "root helper failed: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );

    let raw = fs::read_to_string(&trace_out).expect("final chrome trace json exists");
    let doc: Value = serde_json::from_str(&raw).expect("valid trace json");
    let events = doc["traceEvents"].as_array().expect("traceEvents array");

    let names: HashSet<&str> = events.iter().filter_map(|e| e["name"].as_str()).collect();
    assert!(names.contains("root_process"), "events: {events:?}");
    assert!(names.contains("child_containment_span"), "events: {events:?}");
    assert!(names.contains("child_captured_span"), "events: {events:?}");

    let pids: HashSet<u64> = events.iter().filter_map(|e| e["pid"].as_u64()).collect();
    assert_eq!(pids.len(), 3, "expected 3 distinct PIDs in {events:?}");

    for event in events {
        assert_eq!(event["ph"], "X");
        assert!(event["ts"].as_f64().unwrap() >= 0.0);
        assert!(event["dur"].as_f64().unwrap() > 0.0);
    }
    assert!(
        !dir.path().join("merged.trace.json.events.jsonl").exists(),
        "sidecar should be cleaned up on finalize"
    );
}
