use std::sync::{Mutex, MutexGuard};

use super::*;

static SCOPE_TEST_LOCK: Mutex<()> = Mutex::new(());

struct EnabledGuard {
    _lock: MutexGuard<'static, ()>,
    prev: bool,
}

impl EnabledGuard {
    fn new(enabled: bool) -> Self {
        let lock = SCOPE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = is_enabled();
        reset_thread_state();
        set_enabled(enabled);
        Self { _lock: lock, prev }
    }
}

impl Drop for EnabledGuard {
    fn drop(&mut self) {
        reset_thread_state();
        set_enabled(self.prev);
    }
}

#[test]
fn disabled_profiler_does_not_accumulate_spans_or_metrics() {
    let _guard = EnabledGuard::new(false);
    begin("never_recorded");
    let _scope = ScopeGuard::new_static("also_skipped");
    counter("calls", 5);
    counter_static("static_calls", -2);
    gauge("fps", 60.0);
    gauge_static("static_fps", 120.0);
    end();
    drop(_scope);

    THREAD_STATE.with(|state| {
        let s = state.borrow();
        assert!(s.span_stack.is_empty());
        assert!(s.completed_spans.is_empty());
        assert!(s.counters.is_empty());
        assert!(s.gauges.is_empty());
        assert_eq!(s.dropped_spans, 0);
    });
}

#[test]
fn reset_thread_state_clears_active_spans_and_metrics() {
    let _guard = EnabledGuard::new(true);
    begin("outer_unfinished");
    counter("items", 3);
    gauge("load", 0.5);
    begin("inner");
    end();

    reset_thread_state();
    assert!(take_spans().is_empty());
    assert!(take_counters().is_empty());
    assert!(take_gauges().is_empty());
    assert_eq!(take_dropped_spans(), 0);
    THREAD_STATE.with(|state| assert!(state.borrow().span_stack.is_empty()));
}

#[test]
fn static_scopes_and_typed_metrics_preserve_order_depth_and_semantics() {
    let _guard = EnabledGuard::new(true);
    reserve(4, 8);
    {
        let _scope = ScopeGuard::new_static("static");
        counter_static("active", 33);
        counter("active", -3);
        gauge_static("spare_bytes", 1024.0);
        gauge("spare_bytes", 2048.0);
        gauge("ignored_nan", f64::NAN);
        gauge("ignored_inf", f64::INFINITY);
        begin("dynamic");
        end();
    }
    let samples = take_thread_samples();
    assert_eq!(
        samples
            .spans
            .iter()
            .map(|s| (s.name.as_str(), s.depth))
            .collect::<Vec<_>>(),
        vec![("dynamic", 1), ("static", 0)]
    );
    assert_eq!(
        samples.counters,
        vec![CounterRecord {
            name: "active".into(),
            value: 30,
        }]
    );
    assert_eq!(
        samples.gauges,
        vec![GaugeRecord {
            name: "spare_bytes".into(),
            value: 2048.0,
        }]
    );
    assert_eq!(samples.dropped_spans, 0);
}

#[test]
fn interner_reuses_symbol_ids_across_calls() {
    let _guard = EnabledGuard::new(true);
    for _ in 0..5 {
        let _s = ScopeGuard::new("repeated_scope");
        counter("repeated_counter", 1);
        gauge("repeated_gauge", 1.0);
    }
    let interned_count = THREAD_STATE.with(|state| state.borrow().interner.entries.len());
    assert_eq!(interned_count, 3);
    let _ = take_thread_samples();
    for _ in 0..5 {
        let _s = ScopeGuard::new("repeated_scope");
    }
    let after = THREAD_STATE.with(|state| state.borrow().interner.entries.len());
    assert_eq!(after, 3);
}

#[test]
fn max_spans_per_frame_caps_and_tracks_dropped_spans() {
    let _guard = EnabledGuard::new(true);
    for _ in 0..(MAX_SPANS_PER_FRAME + 25) {
        begin_static("hot");
        end();
    }
    let spans = take_spans();
    assert_eq!(spans.len(), MAX_SPANS_PER_FRAME);
    assert_eq!(take_dropped_spans(), 25);

    append_spans(vec![
        SpanRecord {
            name: "a".into(),
            start_us: 0.0,
            duration_us: 1.0,
            depth: 0,
            thread_id: 1,
        };
        MAX_SPANS_PER_FRAME + 7
    ]);
    assert_eq!(take_spans().len(), MAX_SPANS_PER_FRAME);
    assert_eq!(take_dropped_spans(), 7);
}

#[test]
fn begin_end_produces_span() {
    let _guard = EnabledGuard::new(true);
    let origin = Instant::now();
    set_frame_origin(origin);
    begin("test_scope");
    std::thread::sleep(std::time::Duration::from_micros(50));
    end();

    let spans = take_spans();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name, "test_scope");
    assert_eq!(spans[0].depth, 0);
    assert!(spans[0].duration_us > 0.0);
    assert!(spans[0].start_us >= 0.0);
}

#[test]
fn nested_scopes() {
    let _guard = EnabledGuard::new(true);
    set_frame_origin(Instant::now());
    begin("outer");
    begin("inner");
    end();
    end();

    let spans = take_spans();
    assert_eq!(spans.len(), 2);
    assert_eq!(spans[0].name, "inner");
    assert_eq!(spans[0].depth, 1);
    assert_eq!(spans[1].name, "outer");
    assert_eq!(spans[1].depth, 0);
}

#[test]
fn scope_guard_drop() {
    let _guard = EnabledGuard::new(true);
    set_frame_origin(Instant::now());
    {
        let _s = ScopeGuard::new("guarded");
    }
    let spans = take_spans();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name, "guarded");
}

#[test]
fn imbalanced_end_no_panic() {
    let _guard = EnabledGuard::new(true);
    end();
    assert!(take_spans().is_empty());
}

#[test]
fn take_spans_clears() {
    let _guard = EnabledGuard::new(true);
    begin("a");
    end();
    assert_eq!(take_spans().len(), 1);
    assert!(take_spans().is_empty());
}

#[test]
fn take_spans_preserves_completed_buffer_capacity() {
    let _guard = EnabledGuard::new(true);
    reserve(4, 32);
    let capacity = THREAD_STATE.with(|state| state.borrow().completed_spans.capacity());
    begin("a");
    end();
    assert_eq!(take_spans().len(), 1);
    THREAD_STATE.with(|state| assert!(state.borrow().completed_spans.capacity() >= capacity));
}

#[test]
fn worker_samples_reach_the_thread_that_appends_them() {
    let _guard = EnabledGuard::new(true);
    let origin = Instant::now();
    set_frame_origin(origin);

    let worker = std::thread::spawn(move || {
        set_frame_origin(origin);
        {
            let _span = ScopeGuard::new("worker_scope");
            counter("jobs", 4);
            gauge("worker_load", 0.75);
        }
        take_thread_samples()
    })
    .join()
    .unwrap();

    counter("jobs", 2);
    append_thread_samples(worker);

    let samples = take_thread_samples();
    assert_eq!(samples.spans.len(), 1);
    assert_eq!(samples.spans[0].name, "worker_scope");
    assert_eq!(
        samples.counters,
        vec![CounterRecord {
            name: "jobs".into(),
            value: 6,
        }]
    );
    assert_eq!(
        samples.gauges,
        vec![GaugeRecord {
            name: "worker_load".into(),
            value: 0.75,
        }]
    );
}

#[cfg(feature = "profiler-tracy")]
#[test]
fn live_tracy_scopes_do_not_accumulate_completed_worker_spans() {
    let _guard = EnabledGuard::new(true);
    crate::tracy::set_enabled(true);
    std::thread::spawn(|| {
        for _ in 0..10 {
            let _span = crate::tracy::scope("record pass");
        }
        assert!(take_spans().is_empty());
        begin("nested live scope");
        crate::tracy::set_enabled(false);
        end();
        assert_eq!(take_spans().len(), 1);
        THREAD_STATE.with(|state| assert!(state.borrow().span_stack.is_empty()));
    })
    .join()
    .unwrap();
    crate::tracy::set_enabled(false);
}
