use super::outcomes::reported_outcome;
use acacia_ecs::World;
use acacia_tween::{TweenCancellationToken, TweenClip, TweenClock, TweenOutcome, TweenUpdatePhase, runtime};
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    task::{Context, Poll, Wake, Waker},
};

struct WakeCount {
    calls: AtomicUsize,
    panics: bool,
}
impl Wake for WakeCount {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.calls.fetch_add(1, Ordering::Relaxed);
        assert!(!self.panics, "executor waker failed");
    }
}

#[test]
fn dropping_a_future_releases_its_waker_but_keeps_requested_playback_cancellation() {
    let mut world = World::new();
    let handle = acacia_tween::engine::clip_play(&TweenClip::delay(10.0).unwrap(), &mut world).unwrap();
    let token = TweenCancellationToken::new();
    let mut wait = Box::pin(acacia_tween::engine::handle_wait_async(&handle, &mut world, Some(&token)).unwrap());
    let counter = Arc::new(WakeCount {
        calls: AtomicUsize::new(0),
        panics: false,
    });
    let waker = Waker::from(counter.clone());
    assert!(wait.as_mut().poll(&mut Context::from_waker(&waker)).is_pending());
    assert_eq!(Arc::strong_count(&counter), 3);
    drop(wait);
    assert_eq!(Arc::strong_count(&counter), 2);
    acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
    token.cancel();
    runtime::advance(&mut world, 0.0, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Canceled);
    assert_eq!(counter.calls.load(Ordering::Relaxed), 0);
}

#[test]
fn a_panicking_waker_cannot_strand_another_waiter_or_termination_delivery() {
    let mut world = World::new();
    let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.0).unwrap(), &mut world).unwrap();
    let first = Arc::new(WakeCount {
        calls: AtomicUsize::new(0),
        panics: true,
    });
    let second = Arc::new(WakeCount {
        calls: AtomicUsize::new(0),
        panics: false,
    });
    let first_waker = Waker::from(first.clone());
    let second_waker = Waker::from(second.clone());
    let mut a = Box::pin(acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap());
    let mut b = Box::pin(acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap());
    assert!(a.as_mut().poll(&mut Context::from_waker(&first_waker)).is_pending());
    assert!(b.as_mut().poll(&mut Context::from_waker(&second_waker)).is_pending());
    let called = Arc::new(AtomicUsize::new(0));
    let observed = called.clone();
    acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
        observed.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    runtime::advance(&mut world, 1.0, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(second.calls.load(Ordering::Relaxed), 1);
    assert_eq!(called.load(Ordering::Relaxed), 0);
    assert!(
        matches!(b.as_mut().poll(&mut Context::from_waker(&second_waker)), Poll::Ready(Some(result)) if result.outcome == TweenOutcome::Completed)
    );
    assert_eq!(runtime::dispatch(&mut world).len(), 1);
    assert_eq!(called.load(Ordering::Relaxed), 1);
    assert!(runtime::dispatch(&mut world).is_empty());
}

#[test]
fn an_already_canceled_token_retires_an_unstarted_playback() {
    let mut world = World::new();
    let handle = acacia_tween::engine::clip_play(&TweenClip::delay(10.0).unwrap(), &mut world).unwrap();
    let token = TweenCancellationToken::new();
    token.cancel();
    let mut wait = Box::pin(acacia_tween::engine::handle_wait_async(&handle, &mut world, Some(&token)).unwrap());
    runtime::advance(&mut world, 0.0, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(
        matches!(wait.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Ready(Some(result)) if result.outcome == TweenOutcome::Canceled)
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn every_outcome_readies_waiters_before_user_callback_dispatch() {
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::{TweenConflictPolicy, TweenPlugin, TweenSettings, TweenTarget};

    for outcome in [
        TweenOutcome::Completed,
        TweenOutcome::Killed,
        TweenOutcome::Canceled,
        TweenOutcome::Replaced,
        TweenOutcome::TargetDestroyed,
        TweenOutcome::BindingInvalidated,
        TweenOutcome::SessionReset,
        TweenOutcome::ConflictRejected,
    ] {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        let settings = TweenSettings {
            clock: TweenClock::Manual,
            ..Default::default()
        };
        let clip = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            acacia_core::Vector3::UNIT_X,
            1.,
            settings.clone(),
        )
        .unwrap();
        if outcome == TweenOutcome::ConflictRejected {
            acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
            TweenPlugin::advance_manual(&mut world, 0.).unwrap();
        }
        let handle = acacia_tween::engine::clip_play(
            &clip
                .with(TweenSettings {
                    conflict: if outcome == TweenOutcome::ConflictRejected {
                        TweenConflictPolicy::Reject
                    } else {
                        TweenConflictPolicy::Replace
                    },
                    ..settings
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let observed = calls.clone();
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
            observed.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        let token = TweenCancellationToken::new();
        let mut wait = Box::pin(acacia_tween::engine::handle_wait_async(&handle, &mut world, Some(&token)).unwrap());
        let wakes = Arc::new(WakeCount {
            calls: AtomicUsize::new(0),
            panics: false,
        });
        let waker = Waker::from(wakes.clone());
        assert!(wait.as_mut().poll(&mut Context::from_waker(&waker)).is_pending());
        let mut world = Some(world);
        let active = world.as_mut().unwrap();
        match outcome {
            TweenOutcome::Completed => acacia_tween::engine::handle_complete(&handle, active).unwrap(),
            TweenOutcome::Killed => acacia_tween::engine::handle_kill(&handle, active).unwrap(),
            TweenOutcome::Canceled => {
                acacia_tween::engine::handle_pause(&handle, active).unwrap();
                token.cancel();
                TweenPlugin::advance_manual(active, 0.).unwrap();
            }
            TweenOutcome::Replaced => {
                TweenPlugin::advance_manual(active, 0.).unwrap();
                acacia_tween::engine::clip_play(&clip, active).unwrap();
                TweenPlugin::advance_manual(active, 0.).unwrap();
            }
            TweenOutcome::TargetDestroyed => {
                acacia_tween::engine::handle_pause(&handle, active).unwrap();
                active.despawn(entity);
                TweenPlugin::advance_manual(active, 0.).unwrap();
            }
            TweenOutcome::BindingInvalidated => {
                acacia_tween::engine::handle_pause(&handle, active).unwrap();
                active.remove_component::<Transform3D>(entity);
                TweenPlugin::advance_manual(active, 0.).unwrap();
            }
            TweenOutcome::SessionReset => drop(world.take()),
            TweenOutcome::ConflictRejected => TweenPlugin::advance_manual(active, 0.).unwrap(),
        }
        assert_eq!(wakes.calls.load(Ordering::Relaxed), 1);
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert!(
            matches!(wait.as_mut().poll(&mut Context::from_waker(&waker)), Poll::Ready(Some(result)) if result.outcome == outcome && result.id == handle.id())
        );
        if let Some(world) = &mut world {
            assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
            assert_eq!(calls.load(Ordering::Relaxed), 1);
        }
        assert_eq!(wakes.calls.load(Ordering::Relaxed), 1);
    }
}
