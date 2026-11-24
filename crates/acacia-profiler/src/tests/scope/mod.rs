use super::*;

#[test]
fn static_scopes_and_numeric_samples_preserve_order_and_depth() {
    let _ = take_spans();
    reserve(4, 8);
    {
        let _scope = ScopeGuard::new_static("static");
        counter("active", 33);
        begin("dynamic");
        end();
    }
    let spans = take_spans();
    assert_eq!(
        spans
            .iter()
            .map(|s| (s.name.as_str(), s.depth))
            .collect::<Vec<_>>(),
        vec![("active=33", 1), ("dynamic", 1), ("static", 0)]
    );
    assert_eq!(spans[0].duration_us, 0.0);
}

#[test]
fn begin_end_produces_span() {
    let origin = Instant::now();
    set_frame_origin(origin);
    begin_at("test_span", origin + std::time::Duration::from_micros(25));
    end_at(origin + std::time::Duration::from_micros(125));

    let spans = take_spans();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name, "test_span");
    assert_eq!(spans[0].start_us, 25.0);
    assert_eq!(spans[0].duration_us, 100.0);
    assert_eq!(spans[0].depth, 0);
}

#[test]
fn nested_scopes() {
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
    set_frame_origin(Instant::now());
    {
        let _guard = ScopeGuard::new("guarded");
    }

    let spans = take_spans();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name, "guarded");
}

#[test]
fn take_spans_clears() {
    set_frame_origin(Instant::now());
    begin("a");
    end();

    let spans1 = take_spans();
    assert_eq!(spans1.len(), 1);

    let spans2 = take_spans();
    assert!(spans2.is_empty());
}

#[test]
fn take_spans_preserves_completed_buffer_capacity() {
    COMPLETED_SPANS.with(|spans| spans.borrow_mut().reserve(4));
    let capacity = COMPLETED_SPANS.with(|spans| spans.borrow().capacity());

    set_frame_origin(Instant::now());
    begin("capacity");
    end();
    let spans = take_spans();

    assert_eq!(spans.len(), 1);
    COMPLETED_SPANS.with(|completed| {
        let completed = completed.borrow();
        assert!(completed.is_empty());
        assert_eq!(completed.capacity(), capacity);
    });
}

#[test]
fn worker_spans_reach_the_thread_that_appends_them() {
    let origin = Instant::now();
    set_frame_origin(origin);
    let carried_origin = frame_origin().expect("origin was just set");
    let spans = std::thread::spawn(move || {
        set_frame_origin(carried_origin);
        begin_at(
            "worker",
            carried_origin + std::time::Duration::from_micros(40),
        );
        end_at(carried_origin + std::time::Duration::from_micros(90));
        take_spans()
    })
    .join()
    .unwrap();

    append_spans(spans);
    let spans = take_spans();

    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name, "worker");
    assert_eq!(spans[0].start_us, 40.0);
    assert_eq!(spans[0].duration_us, 50.0);
    assert_ne!(spans[0].thread_id, thread_id());
}

#[test]
fn imbalanced_end_no_panic() {
    end();
    let spans = take_spans();
    assert!(spans.is_empty());
}

#[cfg(feature = "profiler-tracy")]
#[test]
fn live_tracy_scopes_do_not_accumulate_completed_worker_spans() {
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
        SPAN_STACK.with(|stack| assert!(stack.borrow().is_empty()));
    })
    .join()
    .unwrap();
    crate::tracy::set_enabled(false);
}
