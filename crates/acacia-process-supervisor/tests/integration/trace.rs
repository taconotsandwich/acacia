use std::{
    collections::HashSet,
    fs,
    path::PathBuf,
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use acacia_process_supervisor::{
    ProcessContainment, TRACE_EPOCH_NS_ENV, TRACE_OUT_ENV, TraceConfig, init_process_logging, propagate_trace_env,
    run_captured,
};
use serde_json::Value;
use tracing_subscriber::{Registry, layer};

const HELPER_ROLE_ENV: &str = "ACACIA_TRACE_TEST_ROLE";
const HELPER_TRACE_OUT_ENV: &str = "ACACIA_TRACE_TEST_OUT";

struct RecordingLayer {
    messages: Arc<Mutex<Vec<String>>>,
}

struct MessageRecorder(String);

impl tracing::field::Visit for MessageRecorder {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = format!("{value:?}");
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        if field.name() == "message" {
            self.0 = value.to_owned();
        }
    }
}

impl layer::Layer<Registry> for RecordingLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: layer::Context<'_, Registry>) {
        let mut recorder = MessageRecorder(String::new());
        event.record(&mut recorder);
        self.messages.lock().unwrap().push(recorder.0);
    }
}

#[test]
#[ignore = "subprocess helper"]
fn multi_process_trace_helper() {
    let role = std::env::var(HELPER_ROLE_ENV).expect("helper role env");
    match role.as_str() {
        "root" => {
            let trace_out = PathBuf::from(std::env::var_os(HELPER_TRACE_OUT_ENV).expect("trace out"));
            let guard = init_process_logging(TraceConfig::new(Some(trace_out)), "warn", None)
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
                    &[],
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
            let _guard = init_process_logging(TraceConfig::default(), "warn", None)
                .expect("init child tracing")
                .expect("child trace guard");
            let _span = tracing::info_span!(target: "acacia::trace_test", "child_containment_span").entered();
            thread::sleep(Duration::from_millis(2));
        }
        "child_captured" => {
            let _guard = init_process_logging(TraceConfig::default(), "warn", None)
                .expect("init captured child tracing")
                .expect("captured child guard");
            let _span = tracing::info_span!(target: "acacia::trace_test", "child_captured_span").entered();
            thread::sleep(Duration::from_millis(2));
        }
        "logging_events" => {
            let guard = init_process_logging(TraceConfig::default(), "warn", None).expect("init logging");
            assert!(guard.is_none());
            tracing::info!(target: "acacia::log_test", "hidden info diagnostic");
            tracing::warn!(target: "acacia::log_test", "visible warn diagnostic");
        }
        "logging_with_trace" => {
            let trace_out = PathBuf::from(std::env::var_os(HELPER_TRACE_OUT_ENV).expect("trace out"));
            let guard = init_process_logging(TraceConfig::new(Some(trace_out)), "warn", None)
                .expect("init logging with trace")
                .expect("trace guard");
            {
                let _span = tracing::info_span!(target: "acacia::trace_test", "traced_under_warn_filter").entered();
                tracing::info!(target: "acacia::log_test", "hidden traced info");
                tracing::warn!(target: "acacia::log_test", "visible traced warn");
            }
            guard.finalize().expect("finalize trace");
        }
        "logging_with_extra_layer" => {
            let messages = Arc::new(Mutex::new(Vec::new()));
            let extra = Box::new(RecordingLayer {
                messages: Arc::clone(&messages),
            });
            let guard = init_process_logging(TraceConfig::default(), "warn", Some(extra)).expect("init logging");
            assert!(guard.is_none());
            tracing::info!(target: "acacia::log_test", "extra layer info");
            tracing::warn!(target: "acacia::log_test", "extra layer warn");
            let recorded = messages.lock().unwrap();
            assert!(
                recorded.iter().any(|message| message == "extra layer info"),
                "{recorded:?}"
            );
            assert!(
                recorded.iter().any(|message| message == "extra layer warn"),
                "{recorded:?}"
            );
        }
        other => panic!("unexpected role: {other}"),
    }
}

fn run_helper(role: &str, rust_log: Option<&str>, trace_out: Option<&std::path::Path>) -> std::process::Output {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "trace::multi_process_trace_helper", "--ignored"])
        .env(HELPER_ROLE_ENV, role)
        .env_remove(TRACE_OUT_ENV)
        .env_remove(TRACE_EPOCH_NS_ENV)
        .env_remove("RUST_LOG");
    if let Some(filter) = rust_log {
        command.env("RUST_LOG", filter);
    }
    if let Some(path) = trace_out {
        command.env(HELPER_TRACE_OUT_ENV, path);
    }
    command.output().unwrap()
}

#[test]
fn process_logging_writes_warn_to_stderr_by_default_and_nothing_to_stdout() {
    let output = run_helper("logging_events", None, None);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "stderr={stderr}");
    assert!(
        !stdout.contains("visible warn diagnostic") && !stdout.contains("hidden info diagnostic"),
        "tracing events reached stdout: {stdout}"
    );
    assert!(stderr.contains("visible warn diagnostic"), "stderr={stderr}");
    assert!(!stderr.contains("hidden info diagnostic"), "stderr={stderr}");
    assert!(!stderr.contains("\x1b["), "piped stderr should not emit ANSI: {stderr}");
}

#[test]
fn process_logging_honors_rust_log_without_writing_to_stdout() {
    let output = run_helper("logging_events", Some("info"), None);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "stderr={stderr}");
    assert!(
        !stdout.contains("visible warn diagnostic") && !stdout.contains("hidden info diagnostic"),
        "tracing events reached stdout: {stdout}"
    );
    assert!(stderr.contains("hidden info diagnostic"), "stderr={stderr}");
    assert!(stderr.contains("visible warn diagnostic"), "stderr={stderr}");
}

#[test]
fn process_logging_records_spans_while_stderr_filter_is_warn() {
    let dir = tempfile::tempdir().unwrap();
    let trace_out = dir.path().join("filtered.trace.json");
    let output = run_helper("logging_with_trace", None, Some(&trace_out));
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "stderr={stderr}");
    assert!(
        !stdout.contains("visible traced warn") && !stdout.contains("hidden traced info"),
        "tracing events reached stdout: {stdout}"
    );
    assert!(stderr.contains("visible traced warn"), "stderr={stderr}");
    assert!(!stderr.contains("hidden traced info"), "stderr={stderr}");

    let raw = fs::read_to_string(&trace_out).expect("trace JSON exists");
    let doc: Value = serde_json::from_str(&raw).expect("valid trace json");
    let events = doc["traceEvents"].as_array().expect("traceEvents array");
    assert!(
        events
            .iter()
            .any(|event| event["name"] == "traced_under_warn_filter" && event["ph"] == "X"),
        "events: {events:?}"
    );
}

#[test]
fn process_logging_delivers_events_to_extra_layer_while_filtering_stderr() {
    let output = run_helper("logging_with_extra_layer", None, None);
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(output.status.success(), "stderr={stderr}");
    assert!(
        !stdout.contains("extra layer warn") && !stdout.contains("extra layer info"),
        "tracing events reached stdout: {stdout}"
    );
    assert!(stderr.contains("extra layer warn"), "stderr={stderr}");
    assert!(!stderr.contains("extra layer info"), "stderr={stderr}");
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
