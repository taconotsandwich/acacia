#[path = "support/outcomes.rs"]
mod outcomes;

use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenError, TweenHandle, TweenOutcome, TweenPlugin, TweenUpdatePhase,
    runtime,
};
use outcomes::{reported_outcome, settled};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Waker},
};

fn delay(world: &mut World) -> TweenHandle {
    TweenClip::delay(1.).unwrap().play(world).unwrap()
}

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn a_retired_handle_reports_nothing_and_ignores_controls() {
    let mut world = World::new();
    let handle = delay(&mut world);
    assert!(handle.is_active(&world));
    assert_eq!(handle.get_snapshot(&world).unwrap().id, handle.id());
    handle.kill(&mut world).unwrap();
    assert!(!handle.is_active(&world));
    assert_eq!(handle.get_snapshot(&world), None);
    handle.pause(&mut world).unwrap();
    handle.resume(&mut world).unwrap();
    handle.kill(&mut world).unwrap();
    handle.cancel(&mut world).unwrap();
    handle.complete(&mut world).unwrap();
    handle.seek(&mut world, 0.5).unwrap();
    handle.set_progress(&mut world, 0.5).unwrap();
    handle.set_time_scale(&mut world, 2.).unwrap();
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Killed);
}

#[test]
fn retirement_callbacks_behave_the_same_with_or_without_a_lease() {
    for leased in [false, true] {
        for kill in [false, true] {
            let mut world = World::new();
            let handle = delay(&mut world);
            let completed = Arc::new(AtomicUsize::new(0));
            let results = Arc::new(Mutex::new(Vec::new()));
            let (count, reported) = (completed.clone(), results.clone());
            handle
                .on_complete(&mut world, move |_| {
                    count.fetch_add(1, Ordering::Relaxed);
                })
                .unwrap()
                .on_terminated(&mut world, move |_, result| {
                    reported.lock().unwrap().push(result);
                })
                .unwrap();
            assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 2);
            // A lease appearing later takes the callbacks over from the playback.
            let wait = leased.then(|| handle.wait_async(&mut world, None).unwrap());
            tick(&mut world, 0.);
            tick(&mut world, 0.25);
            if kill {
                handle.kill(&mut world).unwrap();
            } else {
                tick(&mut world, 1.);
            }
            let report = TweenPlugin::drain_callbacks(&mut world);
            assert!(report.failures.is_empty());
            assert_eq!(report.released, 2);
            assert_eq!(completed.load(Ordering::Relaxed), usize::from(!kill));
            let results = results.lock().unwrap();
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].id, handle.id());
            let (outcome, elapsed, cycles) = if kill {
                (TweenOutcome::Killed, 0.25, 0)
            } else {
                (TweenOutcome::Completed, 1., 1)
            };
            assert_eq!(results[0].outcome, outcome);
            assert_eq!(results[0].elapsed, elapsed);
            assert_eq!(results[0].completed_cycles, cycles);
            assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
            drop(wait);
        }
    }
}

#[test]
fn a_reset_suppresses_completion_but_reports_termination_without_a_lease() {
    let mut world = World::new();
    let handle = delay(&mut world);
    let completed = Arc::new(AtomicUsize::new(0));
    let results = Arc::new(Mutex::new(Vec::new()));
    let (count, reported) = (completed.clone(), results.clone());
    handle
        .on_complete(&mut world, move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap()
        .on_terminated(&mut world, move |_, result| {
            reported.lock().unwrap().push(result.outcome);
        })
        .unwrap();
    handle.complete(&mut world).unwrap();
    assert!(TweenPlugin::reset(&mut world).failures.is_empty());
    assert_eq!(completed.load(Ordering::Relaxed), 0);
    assert_eq!(*results.lock().unwrap(), [TweenOutcome::Completed]);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}

#[test]
fn a_reused_retirement_box_carries_nothing_over_from_its_last_tween() {
    let mut world = World::new();
    let first_calls = Arc::new(AtomicUsize::new(0));
    let results = Arc::new(Mutex::new(Vec::new()));
    let first = delay(&mut world);
    let (complete, terminated) = (first_calls.clone(), first_calls.clone());
    first
        .on_complete(&mut world, move |_| {
            complete.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap()
        .on_terminated(&mut world, move |_, _| {
            terminated.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    first.complete(&mut world).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 2);
    assert_eq!(first_calls.load(Ordering::Relaxed), 2);
    assert_eq!(Arc::strong_count(&first_calls), 1);
    // This one reuses the first's box, and registers only one of the two.
    let second = delay(&mut world);
    let reported = results.clone();
    second
        .on_terminated(&mut world, move |_, result| {
            reported.lock().unwrap().push((result.id, result.outcome));
        })
        .unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
    second.kill(&mut world).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(first_calls.load(Ordering::Relaxed), 2);
    assert_eq!(
        *results.lock().unwrap(),
        [(second.id(), TweenOutcome::Killed)]
    );
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}

#[test]
fn replacing_a_retirement_callback_keeps_one_reservation_and_drops_the_old_one() {
    let mut world = World::new();
    let handle = delay(&mut world);
    let held = Arc::new(());
    let capture = held.clone();
    handle
        .on_complete(&mut world, move |_| {
            let _ = &capture;
        })
        .unwrap();
    assert_eq!(Arc::strong_count(&held), 2);
    handle.on_complete(&mut world, |_| {}).unwrap();
    assert_eq!(Arc::strong_count(&held), 1);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
}

#[test]
fn observers_registered_after_retirement_are_ignored() {
    let mut world = World::new();
    let handle = delay(&mut world);
    handle.kill(&mut world).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let completed = calls.clone();
    handle
        .on_complete(&mut world, move |_| {
            completed.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    let terminated = calls.clone();
    handle
        .on_terminated(&mut world, move |_, _| {
            terminated.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert_eq!(Arc::strong_count(&calls), 1);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}

#[test]
fn a_wait_taken_after_retirement_resolves_to_nothing() {
    let mut world = World::new();
    let handle = delay(&mut world);
    handle.complete(&mut world).unwrap();
    let mut wait = handle.wait_async(&mut world, None).unwrap();
    assert_eq!(
        Pin::new(&mut wait).poll(&mut Context::from_waker(Waker::noop())),
        Poll::Ready(None)
    );
}

#[test]
fn a_wait_taken_while_live_keeps_its_result_after_the_slot_is_reused() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let old = delay(&mut world);
    tick(&mut world, 0.25);
    let mut wait = old.wait_async(&mut world, None).unwrap();
    old.kill(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    let next = delay(&mut world);
    assert_eq!(next.id().to_string()[..25], old.id().to_string()[..25]);
    let result = settled(&mut wait);
    assert_eq!(result.id, old.id());
    assert_eq!(result.outcome, TweenOutcome::Killed);
    assert_eq!(result.elapsed, 0.25);
}

#[test]
fn a_stale_handle_cannot_reach_the_playback_reusing_its_slot() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let old = delay(&mut world);
    old.kill(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    let next = delay(&mut world);
    assert_ne!(old.id(), next.id());
    old.pause(&mut world).unwrap();
    old.kill(&mut world).unwrap();
    old.seek(&mut world, 0.5).unwrap();
    assert!(!old.is_active(&world));
    assert_eq!(old.get_snapshot(&world), None);
    let snapshot = next.get_snapshot(&world).unwrap();
    assert!(next.is_active(&world));
    assert_eq!(snapshot.elapsed, 0.);
    assert_ne!(snapshot.state, acacia_tween::TweenPlaybackState::Paused);
}

#[test]
fn only_observed_playbacks_queue_a_termination_notification() {
    let mut world = World::new();
    let unobserved = delay(&mut world);
    unobserved.kill(&mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
    let observed = delay(&mut world);
    drop(observed.wait_async(&mut world, None).unwrap());
    observed.kill(&mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 1);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).failures.len(), 0);
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
}

#[test]
fn handles_from_a_reset_session_or_another_world_name_nothing() {
    let mut world = World::new();
    let old = delay(&mut world);
    TweenPlugin::reset(&mut world);
    assert_eq!(
        reported_outcome(&mut world, &old),
        TweenOutcome::SessionReset
    );
    assert!(!old.is_active(&world));
    old.kill(&mut world).unwrap();
    let live = delay(&mut world);
    let mut other = World::new();
    assert!(!live.is_active(&other));
    assert_eq!(live.get_snapshot(&other), None);
    delay(&mut other);
    assert!(!live.is_active(&other));
    live.kill(&mut other).unwrap();
    assert!(live.is_active(&world));
}

#[test]
fn a_default_handle_is_invalid_everywhere_it_can_be() {
    let mut world = World::new();
    let handle = TweenHandle::default();
    assert!(!handle.is_active(&world));
    assert_eq!(handle.get_snapshot(&world), None);
    assert_eq!(handle.pause(&mut world), Err(TweenError::InvalidHandle));
    assert_eq!(
        handle.set_progress(&mut world, 0.5),
        Err(TweenError::InvalidHandle)
    );
    assert!(matches!(
        handle.on_complete(&mut world, |_| {}),
        Err(TweenError::InvalidHandle)
    ));
    assert!(matches!(
        handle.on_terminated(&mut world, |_, _| {}),
        Err(TweenError::InvalidHandle)
    ));
    assert!(matches!(
        handle.wait_async(&mut world, None),
        Err(TweenError::InvalidHandle)
    ));
}
