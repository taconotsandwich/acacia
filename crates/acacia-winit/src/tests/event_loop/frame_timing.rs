use super::*;

#[test]
fn native_frame_interval_positive_target_wins() {
    assert_eq!(
        native_frame_interval(120, true, Some(144_000)),
        Some(Duration::from_secs_f64(1.0 / 120.0))
    );
    assert_eq!(
        native_frame_interval(30, false, None),
        Some(Duration::from_secs_f64(1.0 / 30.0))
    );
}

#[test]
fn native_frame_interval_follows_vsync_refresh_rate() {
    for refresh_rate in [60_u32, 120, 144] {
        assert_eq!(
            native_frame_interval(-1, true, Some(refresh_rate * 1_000)),
            Some(Duration::from_secs_f64(1.0 / f64::from(refresh_rate)))
        );
    }
}

#[test]
fn native_frame_interval_uses_safe_vsync_fallback_without_monitor_rate() {
    let fallback = Some(Duration::from_secs_f64(1.0 / 60.0));
    assert_eq!(native_frame_interval(-1, true, None), fallback);
    assert_eq!(native_frame_interval(0, true, None), fallback);
    assert_eq!(native_frame_interval(0, true, Some(0)), fallback);
}

#[test]
fn only_the_present_modes_that_wait_for_refresh_pace_the_loop() {
    assert!(vsynced(PresentMode::On));
    assert!(vsynced(PresentMode::Adaptive));
    assert!(!vsynced(PresentMode::Off));
    assert!(!vsynced(PresentMode::Mailbox));
}

#[test]
fn native_frame_interval_uncaps_only_when_vsync_is_disabled() {
    assert_eq!(native_frame_interval(-1, false, Some(60_000)), None);
    assert_eq!(native_frame_interval(0, false, None), None);
}

#[test]
fn idle_native_loop_sleeps_until_the_earliest_timed_frame() {
    let now = Instant::now();
    assert_eq!(idle_control_flow(now, None), winit::event_loop::ControlFlow::Wait);
    assert_eq!(
        idle_control_flow(now, Some(Duration::from_millis(250))),
        winit::event_loop::ControlFlow::WaitUntil(now + Duration::from_millis(250))
    );
}

#[test]
fn native_frame_due_allows_first_or_uncapped_frame() {
    let now = Instant::now();
    assert!(native_frame_due(None, now, Some(Duration::from_secs_f64(1.0 / 60.0))));
    assert!(native_frame_due(Some(now), now, None));
}

#[test]
fn native_frame_due_throttles_duplicate_redraws() {
    let start = Instant::now();
    let interval = Some(Duration::from_secs_f64(1.0 / 60.0));
    assert!(!native_frame_due(
        Some(start),
        start + Duration::from_millis(8),
        interval
    ));
    assert!(native_frame_due(
        Some(start),
        start + Duration::from_millis(17),
        interval
    ));
}
