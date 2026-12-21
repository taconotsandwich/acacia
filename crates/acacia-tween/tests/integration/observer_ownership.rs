use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenOutcome, TweenPlugin, runtime};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Waker},
};

#[test]
fn replacing_observers_at_capacity_releases_their_captures() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.0).unwrap(), &mut world).unwrap();
    let old = Arc::new(());
    let captured = old.clone();
    acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
        let _keep_alive = &captured;
    })
    .unwrap();
    assert_eq!(Arc::strong_count(&old), 2);
    let current = Arc::new(());
    let captured = current.clone();
    acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
        let _keep_alive = &captured;
    })
    .unwrap();
    assert_eq!(Arc::strong_count(&old), 1);
    let terminal = current.clone();
    acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
        let _keep_alive = &terminal;
    })
    .unwrap();
    assert_eq!(Arc::strong_count(&current), 3);
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(Arc::strong_count(&current), 1);
}

#[test]
fn world_destruction_releases_active_and_queued_observers_even_with_retained_handles() {
    for outcome in [None, Some(TweenOutcome::Completed), Some(TweenOutcome::Killed)] {
        let mut world = World::new();
        let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.0).unwrap(), &mut world).unwrap();
        let witness = Arc::new(());
        let captured = witness.clone();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
            let _keep_alive = &captured;
        })
        .unwrap();
        let captured = witness.clone();
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
            let _keep_alive = &captured;
        })
        .unwrap();
        let mut wait = acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap();
        match outcome {
            Some(TweenOutcome::Completed) => acacia_tween::engine::handle_complete(&handle, &mut world).unwrap(),
            Some(_) => acacia_tween::engine::handle_kill(&handle, &mut world).unwrap(),
            None => (),
        }
        assert_eq!(Arc::strong_count(&witness), 3);
        drop(world);
        assert_eq!(Arc::strong_count(&witness), 1, "{outcome:?}");
        let Poll::Ready(Some(result)) = Pin::new(&mut wait).poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("world destruction settles every wait");
        };
        assert_eq!(result.outcome, outcome.unwrap_or(TweenOutcome::SessionReset));
    }
}
