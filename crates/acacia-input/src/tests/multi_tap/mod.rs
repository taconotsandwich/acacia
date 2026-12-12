use super::*;

fn step(
    tracker: &mut PointerMultiTapTracker,
    time: f64,
    position: [f32; 2],
    down: Option<FeedPointerButton>,
    up: Option<FeedPointerButton>,
    any_held: bool,
) -> u32 {
    tracker.advance(MultiTapSample {
        window: 1,
        pointer: 1,
        time,
        position,
        down,
        up,
        any_held,
    })
}

#[test]
fn double_and_triple_click_count_within_delay_and_slop() {
    let mut tracker = PointerMultiTapTracker::default();
    let pos = [100.0, 80.0];

    // First click
    assert_eq!(
        step(&mut tracker, 0.0, pos, Some(FeedPointerButton::Left), None, true),
        1
    );
    assert_eq!(
        step(&mut tracker, 0.05, pos, None, Some(FeedPointerButton::Left), false),
        1
    );

    // Second click slightly offset within slop and delay -> count 2 on press, hold, and release
    let pos2 = [102.0, 81.0];
    assert_eq!(
        step(&mut tracker, 0.20, pos2, Some(FeedPointerButton::Left), None, true),
        2
    );
    assert_eq!(step(&mut tracker, 0.22, pos2, None, None, true), 2);
    assert_eq!(
        step(&mut tracker, 0.24, pos2, None, Some(FeedPointerButton::Left), false),
        2
    );

    // Third click -> count 3
    assert_eq!(
        step(&mut tracker, 0.40, pos2, Some(FeedPointerButton::Left), None, true),
        3
    );
    assert_eq!(
        step(&mut tracker, 0.42, pos2, None, Some(FeedPointerButton::Left), false),
        3
    );
}

#[test]
fn timeout_drift_button_switch_and_focus_loss_reset_click_count() {
    let mut tracker = PointerMultiTapTracker::default();
    let pos = [40.0, 40.0];

    // Click 1 -> gap timeout -> resets to 1
    assert_eq!(
        step(
            &mut tracker,
            0.0,
            pos,
            Some(FeedPointerButton::Left),
            Some(FeedPointerButton::Left),
            false
        ),
        1
    );
    assert_eq!(
        step(
            &mut tracker,
            0.70,
            pos,
            Some(FeedPointerButton::Left),
            Some(FeedPointerButton::Left),
            false
        ),
        1
    );

    // Click 1 -> moved outside slop before click 2 -> resets to 1
    assert_eq!(
        step(
            &mut tracker,
            0.80,
            [40.0 + 10.0, 40.0],
            Some(FeedPointerButton::Left),
            Some(FeedPointerButton::Left),
            false
        ),
        1
    );

    // Click 1 -> button changed -> resets to 1
    assert_eq!(
        step(
            &mut tracker,
            0.90,
            [50.0, 40.0],
            Some(FeedPointerButton::Right),
            Some(FeedPointerButton::Right),
            false
        ),
        1
    );

    // Focus loss clears active chain -> resets to 1
    tracker.reset_window(1);
    assert_eq!(
        step(
            &mut tracker,
            0.95,
            [50.0, 40.0],
            Some(FeedPointerButton::Right),
            None,
            true
        ),
        1
    );
}

#[test]
fn dragging_or_long_hold_invalidates_multi_tap() {
    let mut tracker = PointerMultiTapTracker::default();
    assert_eq!(
        step(
            &mut tracker,
            0.0,
            [10.0, 10.0],
            Some(FeedPointerButton::Left),
            None,
            true
        ),
        1
    );
    // Long drag far past slop before releasing
    assert_eq!(step(&mut tracker, 0.05, [60.0, 10.0], None, None, true), 1);
    assert_eq!(
        step(
            &mut tracker,
            0.06,
            [60.0, 10.0],
            None,
            Some(FeedPointerButton::Left),
            false
        ),
        1
    );
    // Next click at same spot cannot double-click off a drag release
    assert_eq!(
        step(
            &mut tracker,
            0.15,
            [60.0, 10.0],
            Some(FeedPointerButton::Left),
            Some(FeedPointerButton::Left),
            false
        ),
        1
    );
}

#[test]
fn the_platform_thresholds_decide_what_chains() {
    let click = |tracker: &mut PointerMultiTapTracker, time: f64, position: [f32; 2]| {
        step(tracker, time, position, Some(FeedPointerButton::Left), None, true);
        step(
            tracker,
            time + 0.01,
            position,
            None,
            Some(FeedPointerButton::Left),
            false,
        )
    };

    let mut slow = PointerMultiTapTracker::default();
    slow.set_thresholds(0.9, 5.0);
    click(&mut slow, 0.0, [10.0, 10.0]);
    assert_eq!(
        click(&mut slow, 0.8, [10.0, 10.0]),
        2,
        "a longer interval chains a slower click"
    );

    let mut tight = PointerMultiTapTracker::default();
    tight.set_thresholds(0.5, 1.0);
    click(&mut tight, 0.0, [10.0, 10.0]);
    assert_eq!(
        click(&mut tight, 0.1, [12.0, 10.0]),
        1,
        "a smaller slop breaks a drifted click"
    );
}

#[test]
fn a_cancelled_pointer_starts_its_next_streak_over() {
    let mut tracker = PointerMultiTapTracker::default();
    let tap = |tracker: &mut PointerMultiTapTracker, time: f64, down: bool| {
        tracker.advance(MultiTapSample {
            window: 1,
            pointer: 2,
            time,
            position: [0.0, 0.0],
            down: down.then_some(FeedPointerButton::Left),
            up: (!down).then_some(FeedPointerButton::Left),
            any_held: down,
        })
    };
    tap(&mut tracker, 0.0, true);
    tap(&mut tracker, 0.05, false);
    assert_eq!(tap(&mut tracker, 0.1, true), 2);
    tracker.cancel_pointer(1, 2);
    assert_eq!(tracker.active_count(1, 2), 0);
    assert_eq!(tap(&mut tracker, 0.15, true), 1);

    // Another pointer's streak is its own.
    tracker.advance(MultiTapSample {
        window: 1,
        pointer: 3,
        time: 0.2,
        position: [0.0, 0.0],
        down: Some(FeedPointerButton::Left),
        up: None,
        any_held: true,
    });
    tracker.cancel_pointer(1, 2);
    assert_eq!(tracker.active_count(1, 3), 1);
}
