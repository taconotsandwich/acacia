use super::outcomes::{reported_outcome, settled};
use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenError, TweenHandle, TweenOutcome, TweenPlugin, TweenUpdatePhase, runtime,
};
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
    acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), world).unwrap()
}

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn a_retired_handle_reports_nothing_and_ignores_controls() {
    let mut world = World::new();
    let handle = delay(&mut world);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap().id,
        handle.id()
    );
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(acacia_tween::engine::handle_get_snapshot(&handle, &world), None);
    acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
    acacia_tween::engine::handle_resume(&handle, &mut world).unwrap();
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    acacia_tween::engine::handle_cancel(&handle, &mut world).unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.5).unwrap();
    acacia_tween::engine::handle_set_progress(&handle, &mut world, 0.5).unwrap();
    acacia_tween::engine::handle_set_time_scale(&handle, &mut world, 2.).unwrap();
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
            acacia_tween::engine::handle_on_terminated(
                acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
                    count.fetch_add(1, Ordering::Relaxed);
                })
                .unwrap(),
                &mut world,
                move |_, result| {
                    reported.lock().unwrap().push(result);
                },
            )
            .unwrap();
            assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 2);
            // A lease appearing later takes the callbacks over from the playback.
            let wait = leased.then(|| acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap());
            tick(&mut world, 0.);
            tick(&mut world, 0.25);
            if kill {
                acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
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
    acacia_tween::engine::handle_on_terminated(
        acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap(),
        &mut world,
        move |_, result| {
            reported.lock().unwrap().push(result.outcome);
        },
    )
    .unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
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
    acacia_tween::engine::handle_on_terminated(
        acacia_tween::engine::handle_on_complete(&first, &mut world, move |_| {
            complete.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap(),
        &mut world,
        move |_, _| {
            terminated.fetch_add(1, Ordering::Relaxed);
        },
    )
    .unwrap();
    acacia_tween::engine::handle_complete(&first, &mut world).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 2);
    assert_eq!(first_calls.load(Ordering::Relaxed), 2);
    assert_eq!(Arc::strong_count(&first_calls), 1);
    // This one reuses the first's box, and registers only one of the two.
    let second = delay(&mut world);
    let reported = results.clone();
    acacia_tween::engine::handle_on_terminated(&second, &mut world, move |_, result| {
        reported.lock().unwrap().push((result.id, result.outcome));
    })
    .unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
    acacia_tween::engine::handle_kill(&second, &mut world).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(first_calls.load(Ordering::Relaxed), 2);
    assert_eq!(*results.lock().unwrap(), [(second.id(), TweenOutcome::Killed)]);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
}

#[test]
fn replacing_a_retirement_callback_keeps_one_reservation_and_drops_the_old_one() {
    let mut world = World::new();
    let handle = delay(&mut world);
    let held = Arc::new(());
    let capture = held.clone();
    acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
        let _ = &capture;
    })
    .unwrap();
    assert_eq!(Arc::strong_count(&held), 2);
    acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| {}).unwrap();
    assert_eq!(Arc::strong_count(&held), 1);
    assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
}

#[test]
fn observers_registered_after_retirement_are_ignored() {
    let mut world = World::new();
    let handle = delay(&mut world);
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let completed = calls.clone();
    acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
        completed.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    let terminated = calls.clone();
    acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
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
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    let mut wait = acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap();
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
    let mut wait = acacia_tween::engine::handle_wait_async(&old, &mut world, None).unwrap();
    acacia_tween::engine::handle_kill(&old, &mut world).unwrap();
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
    acacia_tween::engine::handle_kill(&old, &mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    let next = delay(&mut world);
    assert_ne!(old.id(), next.id());
    acacia_tween::engine::handle_pause(&old, &mut world).unwrap();
    acacia_tween::engine::handle_kill(&old, &mut world).unwrap();
    acacia_tween::engine::handle_seek(&old, &mut world, 0.5).unwrap();
    assert!(!acacia_tween::engine::handle_is_active(&old, &world));
    assert_eq!(acacia_tween::engine::handle_get_snapshot(&old, &world), None);
    let snapshot = acacia_tween::engine::handle_get_snapshot(&next, &world).unwrap();
    assert!(acacia_tween::engine::handle_is_active(&next, &world));
    assert_eq!(snapshot.elapsed, 0.);
    assert_ne!(snapshot.state, acacia_tween::TweenPlaybackState::Paused);
}

#[test]
fn only_observed_playbacks_queue_a_termination_notification() {
    let mut world = World::new();
    let unobserved = delay(&mut world);
    acacia_tween::engine::handle_kill(&unobserved, &mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
    let observed = delay(&mut world);
    drop(acacia_tween::engine::handle_wait_async(&observed, &mut world, None).unwrap());
    acacia_tween::engine::handle_kill(&observed, &mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 1);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).failures.len(), 0);
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
}

#[test]
fn handles_from_a_reset_session_or_another_world_name_nothing() {
    let mut world = World::new();
    let old = delay(&mut world);
    TweenPlugin::reset(&mut world);
    assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::SessionReset);
    assert!(!acacia_tween::engine::handle_is_active(&old, &world));
    acacia_tween::engine::handle_kill(&old, &mut world).unwrap();
    let live = delay(&mut world);
    let mut other = World::new();
    assert!(!acacia_tween::engine::handle_is_active(&live, &other));
    assert_eq!(acacia_tween::engine::handle_get_snapshot(&live, &other), None);
    delay(&mut other);
    assert!(!acacia_tween::engine::handle_is_active(&live, &other));
    acacia_tween::engine::handle_kill(&live, &mut other).unwrap();
    assert!(acacia_tween::engine::handle_is_active(&live, &world));
}

#[test]
fn a_default_handle_is_invalid_everywhere_it_can_be() {
    let mut world = World::new();
    let handle = TweenHandle::default();
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(acacia_tween::engine::handle_get_snapshot(&handle, &world), None);
    assert_eq!(
        acacia_tween::engine::handle_pause(&handle, &mut world),
        Err(TweenError::InvalidHandle)
    );
    assert_eq!(
        acacia_tween::engine::handle_set_progress(&handle, &mut world, 0.5),
        Err(TweenError::InvalidHandle)
    );
    assert!(matches!(
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| {}),
        Err(TweenError::InvalidHandle)
    ));
    assert!(matches!(
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, |_, _| {}),
        Err(TweenError::InvalidHandle)
    ));
    assert!(matches!(
        acacia_tween::engine::handle_wait_async(&handle, &mut world, None),
        Err(TweenError::InvalidHandle)
    ));
}
