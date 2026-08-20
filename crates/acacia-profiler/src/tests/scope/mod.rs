
use super::*;

#[test]
fn begin_end_produces_span() {
    set_frame_origin(Instant::now());
    begin("test_span");
    std::thread::sleep(std::time::Duration::from_micros(100));
    end();

    let spans = take_spans();
    assert_eq!(spans.len(), 1);
    assert_eq!(spans[0].name, "test_span");
    assert!(spans[0].duration_us > 0.0);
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
fn imbalanced_end_no_panic() {
    end();
    let spans = take_spans();
    assert!(spans.is_empty());
}
