use std::{ffi::OsStr, fs, process::Command, sync::Mutex, thread, time::Duration};

use serde_json::Value;
use tracing_subscriber::layer::SubscriberExt;

#[cfg(unix)]
use crate::LineChannel;
use crate::{
    TRACE_EPOCH_NS_ENV, TRACE_OUT_ENV, TraceWriterLayer, finalize_trace, propagate_trace_env,
    trace_env::{clear_active_trace_env_if_matches, set_active_trace_env},
};

static TRACE_ENV_TEST_LOCK: Mutex<()> = Mutex::new(());

#[test]
fn trace_writer_layer_emits_chrome_duration_events_and_finalizes() {
    let dir = tempfile::tempdir().unwrap();
    let trace_path = dir.path().join("nested").join("build.trace.json");
    let epoch_ns = 1_000_000_000u128;
    let layer = TraceWriterLayer::new(trace_path.clone(), epoch_ns);
    let subscriber = tracing_subscriber::registry().with(layer);

    acacia_tracing_test_support::with_subscriber(subscriber, || {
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
    let _guard = TRACE_ENV_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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

#[test]
#[cfg(unix)]
fn line_channel_spawn_propagates_active_trace_env() {
    let _guard = TRACE_ENV_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let trace_path = dir.path().join("channel.trace.json");
    set_active_trace_env(trace_path.clone(), 99_000_000);

    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg("IFS= read -r _; printf '%s|%s\\n' \"$ACACIA_TRACE_OUT\" \"$ACACIA_TRACE_EPOCH_NS\"");
    let mut channel = LineChannel::spawn(&mut command, Duration::from_secs(2)).unwrap();
    let (reply, open) = channel.exchange("ping\n".to_owned()).unwrap();
    assert!(open);
    let _ = channel.close(None).unwrap();

    clear_active_trace_env_if_matches(&trace_path);
    assert_eq!(reply, format!("{}|99000000\n", trace_path.display()));
}

#[test]
fn init_process_logging_rejects_invalid_default_filter() {
    let Err(error) = crate::init_process_logging(crate::TraceConfig::default(), "invalid[filter", None) else {
        panic!("invalid default filter should fail");
    };
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn resolve_env_filter_falls_back_on_missing_blank_or_invalid_rust_log() {
    use crate::trace::resolve_env_filter_from;

    assert_eq!(resolve_env_filter_from("warn", None).unwrap().to_string(), "warn");
    assert_eq!(resolve_env_filter_from("warn", Some("")).unwrap().to_string(), "warn");
    assert_eq!(
        resolve_env_filter_from("warn", Some("   ")).unwrap().to_string(),
        "warn"
    );
    assert_eq!(
        resolve_env_filter_from("warn", Some("info")).unwrap().to_string(),
        "info"
    );
    assert_eq!(
        resolve_env_filter_from("warn", Some("bad[filter")).unwrap().to_string(),
        "warn"
    );
}
