use super::*;

#[test]
fn clock_unwraps_across_frames_and_rejects_reset_without_partial_advance() {
    let mut clock = TimestampClock::new(250, Some(8), 1_000_000.0).unwrap();
    assert_eq!(clock.advance(&[252, 3], Some(8)), Some(vec![2, 9]));
    assert_eq!(clock.advance(&[5, 4], Some(8)), None);
    assert_eq!(clock.advance(&[6, 10], Some(8)), Some(vec![12, 16]));
    assert_eq!(clock.advance(&[11], None), None);
}

#[test]
fn clock_rejects_gaps_that_could_hide_multiple_wraps() {
    let mut clock = TimestampClock::new(10, Some(8), 1_000_000.0).unwrap();
    clock.last_sample = Instant::now() - Duration::from_secs(1);
    assert_eq!(clock.advance(&[20], Some(8)), None);
    let mut unknown = TimestampClock::new(10, None, 1.0).unwrap();
    assert_eq!(unknown.advance(&[9], None), None);
}

#[test]
fn abandoned_queries_retire_context_before_upstream_recycles_ids() {
    let context = TracyGpuContext::new_vulkan("cancel test", 0, Some(64), 1.0).unwrap();
    let mut frame = context.frame(1);
    let mut span = context
        .context
        .span_alloc("abandoned", "", file!(), line!())
        .unwrap();
    span.end_zone();
    *frame.spans[0].get_mut().unwrap() = Some(span);
    assert!(context.is_active());
    drop(frame);
    assert!(!context.is_active());
}

#[test]
fn completed_queries_keep_context_active_but_short_results_retire_it() {
    let mut context = TracyGpuContext::new_vulkan("result test", 0, Some(64), 1.0).unwrap();
    let mut complete = context.frame(1);
    let mut span = context
        .context
        .span_alloc("complete", "", file!(), line!())
        .unwrap();
    span.end_zone();
    *complete.spans[0].get_mut().unwrap() = Some(span);
    assert!(context.report(&mut complete, &[1, 2], Some(64)));
    drop(complete);
    assert!(context.is_active());

    let mut short = context.frame(1);
    let mut span = context
        .context
        .span_alloc("short", "", file!(), line!())
        .unwrap();
    span.end_zone();
    *short.spans[0].get_mut().unwrap() = Some(span);
    assert!(!context.report(&mut short, &[], Some(64)));
    assert!(!context.is_active());
}
