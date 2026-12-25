use std::time::{Duration, Instant};

use tracing_subscriber::{Registry, layer::SubscriberExt, registry::LookupSpan};

use super::{SpanTiming, TraceGuard, TraceWriterLayer, Value, finalize_trace, fs};

#[test]
fn dropping_a_root_guard_finalizes_its_events() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("drop.trace.json");
    let layer = TraceWriterLayer::new(output.clone(), 0);
    let guard = TraceGuard {
        shared: layer.shared.clone(),
        is_root: true,
        finalized: false,
    };
    acacia_tracing_test_support::with_subscriber(tracing_subscriber::registry().with(layer), || {
        let _span = tracing::info_span!("finalized_on_drop").entered();
    });
    drop(guard);

    let document: Value = serde_json::from_slice(&fs::read(&output).unwrap()).unwrap();
    let events = document["traceEvents"].as_array().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["name"], "finalized_on_drop");
    assert!(!super::sidecar_path_for(&output).exists());
}

#[test]
fn trace_duration_is_measured_in_microseconds() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("duration.trace.json");
    let layer = TraceWriterLayer::new(output.clone(), 0);
    let started = Instant::now() - Duration::from_secs(1);
    acacia_tracing_test_support::with_subscriber(tracing_subscriber::registry().with(layer), || {
        let span = tracing::info_span!("known_start");
        span.with_subscriber(|(id, dispatch)| {
            let registry = dispatch.downcast_ref::<Registry>().unwrap();
            let span = registry.span(id).unwrap();
            span.extensions_mut().get_mut::<SpanTiming>().unwrap().started_at = started;
        })
        .unwrap();
    });
    let upper_bound_us = started.elapsed().as_secs_f64() * 1_000_000.0;
    finalize_trace(&output).unwrap();

    let document: Value = serde_json::from_slice(&fs::read(output).unwrap()).unwrap();
    let duration = document["traceEvents"][0]["dur"].as_f64().unwrap();
    assert!(duration >= 1_000_000.0, "{duration}");
    assert!(duration <= upper_bound_us, "{duration} > {upper_bound_us}");
}
