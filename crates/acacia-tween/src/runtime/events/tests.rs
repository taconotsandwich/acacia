use super::*;
use crate::{TweenClip, TweenClock, TweenPlugin, TweenUpdatePhase, runtime};
use std::{
    future::Future,
    pin::Pin,
    sync::{Mutex, atomic::AtomicUsize},
    task::{Context, Poll, Waker},
};

#[test]
fn retirement_events_waits_and_callbacks_share_the_winning_result() {
    for winner in [
        TweenOutcome::Completed,
        TweenOutcome::Killed,
        TweenOutcome::Canceled,
        TweenOutcome::Replaced,
        TweenOutcome::TargetDestroyed,
        TweenOutcome::BindingInvalidated,
        TweenOutcome::SessionReset,
        TweenOutcome::ConflictRejected,
    ] {
        for requested in [TweenOutcome::Completed, TweenOutcome::SessionReset] {
            let mut world = World::new();
            TweenPlugin::initialize(&mut world, 4).unwrap();
            let handle = TweenClip::delay(1.).unwrap().play(&mut world).unwrap();
            let lease = handle.lease.as_ref().unwrap();
            let completed = Arc::new(AtomicUsize::new(0));
            let observed = completed.clone();
            handle
                .on_complete(move |_| {
                    observed.fetch_add(1, Ordering::Relaxed);
                })
                .unwrap();
            let terminated = Arc::new(Mutex::new(Vec::new()));
            let observed = terminated.clone();
            handle
                .on_terminated(move |_, result| observed.lock().unwrap().push(result))
                .unwrap();
            let mut wait = handle.wait_async(None).unwrap();
            let mut context = Context::from_waker(Waker::noop());
            assert_eq!(Pin::new(&mut wait).poll(&mut context), Poll::Pending);
            runtime::advance(
                &mut world,
                0.25,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();

            let terminal = world
                .resource_scope::<TweenRuntime, _>(|world, runtime| {
                    let playback = runtime.playbacks.get_mut(lease.id).unwrap();
                    // The update already owns playback/world access. A lease-only
                    // retirement wins before its evaluation and cleanup finish.
                    std::thread::scope(|scope| {
                        scope.spawn(|| lease.terminate(winner)).join().unwrap();
                    });
                    let terminal = lease.snapshot();
                    assert!(playback.evaluate(world, 1., false).unwrap());
                    runtime.retire(world, lease.id, requested);
                    runtime.retire(world, lease.id, requested);
                    runtime.flush_endings();
                    terminal
                })
                .unwrap();
            let result = terminal.result.unwrap();
            assert_eq!(result.outcome, winner);
            assert_eq!(result.elapsed, 0.25);
            assert_eq!(handle.get_snapshot().unwrap(), terminal);
            assert_eq!(Pin::new(&mut wait).poll(&mut context), Poll::Ready(result));
            assert!(terminated.lock().unwrap().is_empty());
            assert_eq!(completed.load(Ordering::Relaxed), 0);

            assert!(runtime::dispatch(&mut world).is_empty());
            assert!(runtime::dispatch(&mut world).is_empty());
            assert_eq!(*terminated.lock().unwrap(), [result]);
            assert_eq!(
                completed.load(Ordering::Relaxed),
                usize::from(winner == TweenOutcome::Completed)
            );
            let statistics = TweenPlugin::get_statistics(&world);
            assert_eq!(statistics.live_tweens, 0);
            assert_eq!(statistics.reserved_callbacks, 0);
            assert_eq!(statistics.pending_notifications, 0);

            world.swap_events();
            let events = world.read_events::<TweenTerminated>().unwrap();
            assert_eq!(events.len(), 1);
            assert_eq!(events[0].tween_id, result.id);
            assert_eq!(events[0].outcome, winner, "requested {requested:?}");
            assert_eq!(events[0].entity, Entity::PLACEHOLDER);
            let events = world.read_events::<TweenCompleted>().unwrap();
            assert_eq!(events.len(), usize::from(winner == TweenOutcome::Completed));
            if winner == TweenOutcome::Completed {
                assert_eq!(events[0].tween_id, result.id);
                assert_eq!(events[0].entity, Entity::PLACEHOLDER);
            }
        }
    }
}
