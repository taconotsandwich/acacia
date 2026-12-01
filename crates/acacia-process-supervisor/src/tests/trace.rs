use std::{ffi::OsStr, fs, process::Command, thread, time::Duration};

use serde_json::Value;
use tracing_subscriber::layer::SubscriberExt;

use crate::{
    TRACE_EPOCH_NS_ENV, TRACE_OUT_ENV, TraceWriterLayer, finalize_trace, propagate_trace_env,
    trace_env::{clear_active_trace_env_if_matches, set_active_trace_env},
};

#[test]
fn trace_writer_layer_emits_chrome_duration_events_and_finalizes() {
    let dir = tempfile::tempdir().unwrap();
    let trace_path = dir.path().join("nested").join("build.trace.json");
    let epoch_ns = 1_000_000_000u128;
    let layer = TraceWriterLayer::new(trace_path.clone(), epoch_ns);
    let subscriber = tracing_subscriber::registry().with(layer);

    tracing::subscriber::with_default(subscriber, || {
        let outer = tracing::info_span!(target: "acacia::test", "outer_span", stage = "compile", count = 3u64);
        let _outer_guard = outer.enter();
        thread::sleep(Duration::from_millis(2));
        let dispatch = tracing::dispatcher::get_default(|current| current.clone());
        let worker_handle = thread::spawn(move || {
            tracing::dispatcher::with_default(&dispatch, || {
                let inner = tracing::info_span!(target: "acacia::worker", "worker_span", ok = true);
                let _inner_guard = inner.enter();
                thread::sleep(Duration::from_millis(1));
            });
        });
        worker_handle.join().unwrap();
    });

    finalize_trace(&trace_path).unwrap();
    let raw = fs::read_to_string(&trace_path).unwrap();
    let parsed: Value = serde_json::from_str(&raw).unwrap();
    let events = parsed["traceEvents"].as_array().expect("traceEvents array");
    assert_eq!(events.len(), 2);
    for event in events {
        assert_eq!(event["ph"], "X");
        assert_eq!(event["pid"], serde_json::json!(std::process::id()));
        assert!(event["tid"].as_u64().unwrap() >= 1);
        assert!(event["ts"].as_f64().unwrap() >= 0.0);
        assert!(event["dur"].as_f64().unwrap() > 0.0);
    }
    let worker = events.iter().find(|e| e["name"] == "worker_span").unwrap();
    assert_eq!(worker["cat"], "acacia::worker");
    assert_eq!(worker["args"]["ok"], true);
    let outer = events.iter().find(|e| e["name"] == "outer_span").unwrap();
    assert_eq!(outer["cat"], "acacia::test");
    assert_eq!(outer["args"]["stage"], "compile");
    assert_eq!(outer["args"]["count"], 3);
    assert_ne!(worker["tid"], outer["tid"]);

    // Second finalize after sidecar cleanup preserves finalized file.
    finalize_trace(&trace_path).unwrap();
    let second: Value = serde_json::from_str(&fs::read_to_string(&trace_path).unwrap()).unwrap();
    assert_eq!(second["traceEvents"].as_array().unwrap().len(), 2);
}

#[test]
fn propagate_trace_env_injects_and_respects_explicit_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let trace_path = dir.path().join("trace.json");
    set_active_trace_env(trace_path.clone(), 42_000_000);

    let mut inherited = Command::new("echo");
    propagate_trace_env(&mut inherited);
    let envs: Vec<_> = inherited
        .get_envs()
        .map(|(k, v)| (k.to_os_string(), v.map(OsStr::to_os_string)))
        .collect();
    assert!(
        envs.iter()
            .any(|(k, v)| k == TRACE_OUT_ENV && v.as_deref() == Some(trace_path.as_os_str()))
    );
    assert!(
        envs.iter()
            .any(|(k, v)| k == TRACE_EPOCH_NS_ENV && v.as_deref() == Some(OsStr::new("42000000")))
    );

    let custom_path = dir.path().join("other.json");
    let mut overridden = Command::new("echo");
    overridden.env(TRACE_OUT_ENV, &custom_path);
    propagate_trace_env(&mut overridden);
    let override_envs: Vec<_> = overridden
        .get_envs()
        .map(|(k, v)| (k.to_os_string(), v.map(OsStr::to_os_string)))
        .collect();
    assert!(
        override_envs
            .iter()
            .any(|(k, v)| k == TRACE_OUT_ENV && v.as_deref() == Some(custom_path.as_os_str()))
    );
    assert!(!override_envs.iter().any(|(k, _)| k == TRACE_EPOCH_NS_ENV));

    clear_active_trace_env_if_matches(&trace_path);
}
