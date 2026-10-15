use acacia_ecs::World;
use acacia_tween::{
    TweenCancellationToken, TweenClip, TweenClock, TweenOutcome, TweenUpdatePhase, runtime,
};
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
    let handle = TweenClip::delay(10.0).unwrap().play(&mut world).unwrap();
    let token = TweenCancellationToken::new();
    let mut wait = Box::pin(handle.wait_async(Some(&token)).unwrap());
    let counter = Arc::new(WakeCount {
        calls: AtomicUsize::new(0),
        panics: false,
    });
    let waker = Waker::from(counter.clone());
    assert!(
        wait.as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    assert_eq!(Arc::strong_count(&counter), 3);
    drop(wait);
    assert_eq!(Arc::strong_count(&counter), 2);
    handle.pause(&mut world).unwrap();
    token.cancel();
    runtime::advance(
        &mut world,
        0.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert_eq!(
        handle.get_snapshot().unwrap().result.unwrap().outcome,
        TweenOutcome::Canceled
    );
    assert_eq!(counter.calls.load(Ordering::Relaxed), 0);
}

#[test]
fn a_panicking_waker_cannot_strand_another_waiter_or_termination_delivery() {
    let mut world = World::new();
    let handle = TweenClip::delay(1.0).unwrap().play(&mut world).unwrap();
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
    let mut a = Box::pin(handle.wait_async(None).unwrap());
    let mut b = Box::pin(handle.wait_async(None).unwrap());
    assert!(
        a.as_mut()
            .poll(&mut Context::from_waker(&first_waker))
            .is_pending()
    );
    assert!(
        b.as_mut()
            .poll(&mut Context::from_waker(&second_waker))
            .is_pending()
    );
    let called = Arc::new(AtomicUsize::new(0));
    let observed = called.clone();
    handle
        .on_terminated(move |_, _| {
            observed.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    runtime::advance(
        &mut world,
        1.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert_eq!(second.calls.load(Ordering::Relaxed), 1);
    assert_eq!(called.load(Ordering::Relaxed), 0);
    assert!(
        matches!(b.as_mut().poll(&mut Context::from_waker(&second_waker)), Poll::Ready(result) if result.outcome == TweenOutcome::Completed)
    );
    assert_eq!(runtime::dispatch(&mut world).len(), 1);
    assert_eq!(called.load(Ordering::Relaxed), 1);
    assert!(runtime::dispatch(&mut world).is_empty());
}

#[test]
fn an_already_canceled_token_retires_an_unstarted_playback() {
    let mut world = World::new();
    let handle = TweenClip::delay(10.0).unwrap().play(&mut world).unwrap();
    let token = TweenCancellationToken::new();
    token.cancel();
    let mut wait = Box::pin(handle.wait_async(Some(&token)).unwrap());
    runtime::advance(
        &mut world,
        0.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert!(
        matches!(wait.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Ready(result) if result.outcome == TweenOutcome::Canceled)
    );
}
