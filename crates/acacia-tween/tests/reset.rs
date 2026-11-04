use acacia_ecs::World;
use acacia_tween::{TweenBindings, TweenClip, TweenError, TweenOutcome, TweenPlugin, TweenPreview};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn reset_reports_cleanup_suppresses_success_and_rejects_creation_until_delivery_ends() {
    let mut world = World::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut handles = Vec::new();
    for index in 0..3 {
        let handle = TweenClip::delay(1.)
            .unwrap()
            .append(TweenClip::callback(|_| panic!("suppressed marker")))
            .unwrap()
            .play(&mut world)
            .unwrap();
        handle
            .on_complete(&mut world, |_| panic!("suppressed completion"))
            .unwrap();
        let calls = calls.clone();
        handle
            .on_terminated(&mut world, move |world, result| {
                calls.fetch_add(1, Ordering::Relaxed);
                assert_eq!(
                    result.outcome,
                    if index == 0 {
                        TweenOutcome::Completed
                    } else {
                        TweenOutcome::SessionReset
                    }
                );
                assert_eq!(
                    TweenClip::delay(1.).unwrap().play(world).unwrap_err(),
                    TweenError::SessionResetInProgress
                );
                assert_eq!(
                    TweenPreview::begin(
                        world,
                        &TweenClip::delay(1.).unwrap(),
                        &TweenBindings::new()
                    )
                    .err(),
                    Some(TweenError::SessionResetInProgress)
                );
                assert_eq!(TweenPlugin::reset(world), Default::default());
                if index == 0 {
                    panic!("termination failed");
                }
            })
            .unwrap();
        if index == 0 {
            handle.complete(&mut world).unwrap();
        }
        if index == 1 {
            handle.pause(&mut world).unwrap();
        }
        handles.push(handle);
    }
    let report = TweenPlugin::reset(&mut world);
    assert_eq!(report.invoked, 3);
    assert_eq!(report.released, 9);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].playback, handles[0].id());
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert!(handles.iter().all(|handle| !handle.is_active(&world)));
    assert_eq!(TweenPlugin::drain_callbacks(&mut world), Default::default());
    assert!(
        TweenClip::delay(1.)
            .unwrap()
            .play(&mut world)
            .unwrap()
            .is_active(&world)
    );
}

#[test]
fn reset_inside_a_callback_finishes_old_cleanup_and_defers_fresh_work() {
    let mut world = World::new();
    let report = Arc::new(Mutex::new(None));
    let saved = report.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let fresh_calls = calls.clone();
    TweenClip::callback(move |world| {
        *saved.lock().unwrap() = Some(TweenPlugin::reset(world));
        let fresh_calls = fresh_calls.clone();
        TweenClip::callback(move |_| {
            fresh_calls.fetch_add(1, Ordering::Relaxed);
        })
        .play(world)
        .unwrap()
        .complete(world)
        .unwrap();
    })
    .play(&mut world)
    .unwrap()
    .complete(&mut world)
    .unwrap();
    TweenClip::callback(|_| panic!("reset must suppress the remaining marker"))
        .play(&mut world)
        .unwrap()
        .complete(&mut world)
        .unwrap();
    let outer = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(outer.invoked, 1);
    assert!(outer.failures.is_empty());
    let reset = report.lock().unwrap().take().unwrap();
    assert_eq!((reset.invoked, reset.released), (0, 2));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let next = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((next.invoked, next.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
