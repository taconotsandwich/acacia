use super::*;

mod clock_table;

#[test]
fn new_starts_at_zero() {
    let time = Time::new();
    assert_eq!(time.delta_time(), 0.0);
    assert_eq!(time.elapsed_time(), 0.0);
    assert_eq!(time.frame_count(), 0);
}

#[test]
#[cfg(feature = "std")]
fn update_advances_frame_count() {
    let mut time = Time::new();
    time.state.update();
    assert_eq!(time.frame_count(), 1);
    time.state.update();
    assert_eq!(time.frame_count(), 2);
}

#[test]
#[cfg(feature = "std")]
fn update_sets_nonnegative_delta() {
    let mut time = Time::new();
    std::thread::sleep(core::time::Duration::from_millis(1));
    time.state.update();
    assert!(time.delta_time() >= 0.0);
}

#[test]
#[cfg(feature = "std")]
fn total_secs_advances() {
    let mut time = Time::new();
    std::thread::sleep(core::time::Duration::from_millis(1));
    time.state.update();
    assert!(time.elapsed_time() > 0.0);
}

/// Each update reads the wall time since the one before, so the real clock
/// never runs ahead of a measurement taken around all of them. A constant
/// delta would claim a thousand seconds for a thousand updates.
#[test]
#[cfg(feature = "std")]
fn updates_advance_by_the_wall_time_between_them() {
    let started = std::time::Instant::now();
    let mut time = Time::new();
    for _ in 0..1_000 {
        time.state.update();
    }
    let measured = started.elapsed().as_secs_f64();
    assert_eq!(time.frame_count(), 1_000);
    // A microsecond covers the rounding of a thousand f64 sums.
    assert!(
        time.unscaled_elapsed_time() <= measured + 1e-6,
        "{} s of updates inside {measured} s",
        time.unscaled_elapsed_time()
    );
}

#[test]
#[cfg(feature = "std")]
fn schedule_update_consumes_host_update_without_resampling() {
    let mut time = Time::new();
    std::thread::sleep(core::time::Duration::from_millis(1));
    time.state.update_before_schedule();
    let delta = time.delta_time();
    let total = time.elapsed_time();
    let frame = time.frame_count();

    std::thread::sleep(core::time::Duration::from_millis(1));
    time.state.update_for_schedule();

    assert_eq!(time.delta_time(), delta);
    assert_eq!(time.elapsed_time(), total);
    assert_eq!(time.frame_count(), frame);
}

#[test]
#[cfg(feature = "std")]
fn schedule_update_advances_when_host_did_not_update() {
    let mut time = Time::new();
    std::thread::sleep(core::time::Duration::from_millis(1));
    time.state.update_for_schedule();
    assert_eq!(time.frame_count(), 1);
    assert!(time.delta_time() > 0.0);
}

#[test]
fn explicit_advance_is_consumed_without_resampling() {
    let mut time = Time::new();
    let delta = core::time::Duration::from_millis(20);

    time.state.advance_before_schedule(delta);
    time.state.update_for_schedule();

    assert_eq!(time.delta_time(), delta.as_secs_f32());
    assert_eq!(time.elapsed_time(), delta.as_secs_f64());
    assert_eq!(time.frame_count(), 1);
}

#[test]
fn explicit_seconds_advance_preserves_the_canonical_f32_value() {
    let mut time = Time::new();
    let delta_secs = 1.0f32 / 144.0;
    assert!(core::time::Duration::from_secs_f32(delta_secs).as_secs_f32() < delta_secs);

    time.state.advance_seconds_before_schedule(delta_secs);
    time.state.update_for_schedule();

    assert_eq!(time.delta_time(), delta_secs);
    assert_eq!(time.elapsed_time(), f64::from(delta_secs));
    assert_eq!(time.frame_count(), 1);
}

#[test]
fn explicit_advances_are_consumed_before_schedule_fallback() {
    let mut time = Time::new();
    time.state
        .advance_before_schedule(core::time::Duration::from_millis(10));
    time.state.advance_seconds_before_schedule(0.25);

    assert_eq!(time.delta_time(), 0.25);
    assert_eq!(time.elapsed_time(), 0.26);
    assert_eq!(time.frame_count(), 2);

    time.state.update_for_schedule();
    assert_eq!(time.delta_time(), 0.25);
    assert_eq!(time.elapsed_time(), 0.26);
    assert_eq!(time.frame_count(), 2);

    time.state.update_for_schedule();
    assert_schedule_fallback(&time);
}

#[cfg(feature = "std")]
fn assert_schedule_fallback(time: &Time) {
    assert!(time.delta_time() >= 0.0);
    assert_eq!(time.frame_count(), 3);
}

#[cfg(not(feature = "std"))]
fn assert_schedule_fallback(time: &Time) {
    assert_eq!(time.delta_time(), 0.0);
    assert_eq!(time.elapsed_time(), 0.26);
    assert_eq!(time.frame_count(), 2);
}
