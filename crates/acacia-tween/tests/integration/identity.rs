use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenCompleted, TweenHandle, TweenId, TweenPlugin, TweenTerminated, runtime};
use std::{
    collections::HashSet,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

#[test]
fn identities_survive_retirement_and_do_not_repeat_across_reuse_reset_or_worlds() {
    assert_eq!(TweenHandle::default().id(), TweenId::INVALID);
    assert!(!TweenId::default().is_valid());
    let mut identities = HashSet::new();
    let mut retained = Vec::new();
    for _ in 0..2 {
        let mut world = World::new();
        TweenPlugin::initialize(&mut world, 1).unwrap();
        for cycle in 0..3 {
            let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap();
            let id = handle.id();
            assert!(id.is_valid());
            assert!(identities.insert(id));
            assert_eq!(
                acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap().id,
                id
            );
            let wait = acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap();
            if cycle == 1 {
                TweenPlugin::reset(&mut world);
            } else {
                acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
            }
            assert_eq!(handle.id(), id);
            retained.push((handle, wait));
        }
    }
    for (handle, mut wait) in retained {
        let Poll::Ready(Some(result)) = Pin::new(&mut wait).poll(&mut Context::from_waker(Waker::noop())) else {
            panic!("every retained playback has retired");
        };
        assert_eq!(result.id, handle.id());
    }
}

#[test]
fn completion_events_and_observers_report_the_same_public_identity() {
    let mut world = World::new();
    let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap();
    let reported = Arc::new(Mutex::new(None));
    let observer = reported.clone();
    acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, result| {
        *observer.lock().unwrap() = Some(result.id)
    })
    .unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    world.swap_events();
    assert_eq!(*reported.lock().unwrap(), Some(handle.id()));
    assert_eq!(world.read_events::<TweenCompleted>().unwrap()[0].tween_id, handle.id());
    assert_eq!(world.read_events::<TweenTerminated>().unwrap()[0].tween_id, handle.id());
}
