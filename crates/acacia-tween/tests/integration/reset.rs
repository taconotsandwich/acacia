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
        let handle = acacia_tween::engine::clip_play(
            &TweenClip::delay(1.)
                .unwrap()
                .append(acacia_tween::engine::clip_callback(|_| panic!("suppressed marker")))
                .unwrap(),
            &mut world,
        )
        .unwrap();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| panic!("suppressed completion")).unwrap();
        let calls = calls.clone();
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |world, result| {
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
                acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), world).unwrap_err(),
                TweenError::SessionResetInProgress
            );
            assert_eq!(
                TweenPreview::begin(world, &TweenClip::delay(1.).unwrap(), &TweenBindings::new()).err(),
                Some(TweenError::SessionResetInProgress)
            );
            assert_eq!(TweenPlugin::reset(world), Default::default());
            if index == 0 {
                panic!("termination failed");
            }
        })
        .unwrap();
        if index == 0 {
            acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
        }
        if index == 1 {
            acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
        }
        handles.push(handle);
    }
    let report = TweenPlugin::reset(&mut world);
    assert_eq!(report.invoked, 3);
    assert_eq!(report.released, 9);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].playback, handles[0].id());
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert!(
        handles
            .iter()
            .all(|handle| !acacia_tween::engine::handle_is_active(handle, &world))
    );
    assert_eq!(TweenPlugin::drain_callbacks(&mut world), Default::default());
    assert!(acacia_tween::engine::handle_is_active(
        &acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap(),
        &world
    ));
}

#[test]
fn reset_inside_a_callback_finishes_old_cleanup_and_defers_fresh_work() {
    let mut world = World::new();
    let report = Arc::new(Mutex::new(None));
    let saved = report.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let fresh_calls = calls.clone();
    acacia_tween::engine::handle_complete(
        &acacia_tween::engine::clip_play(
            &acacia_tween::engine::clip_callback(move |world| {
                *saved.lock().unwrap() = Some(TweenPlugin::reset(world));
                let fresh_calls = fresh_calls.clone();
                acacia_tween::engine::handle_complete(
                    &acacia_tween::engine::clip_play(
                        &acacia_tween::engine::clip_callback(move |_| {
                            fresh_calls.fetch_add(1, Ordering::Relaxed);
                        }),
                        world,
                    )
                    .unwrap(),
                    world,
                )
                .unwrap();
            }),
            &mut world,
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_complete(
        &acacia_tween::engine::clip_play(
            &acacia_tween::engine::clip_callback(|_| panic!("reset must suppress the remaining marker")),
            &mut world,
        )
        .unwrap(),
        &mut world,
    )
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
