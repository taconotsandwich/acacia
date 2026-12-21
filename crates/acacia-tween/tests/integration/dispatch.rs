use acacia_ecs::World;
use acacia_tween::{TweenClip, TweenClock, TweenPlugin, TweenRepeat, TweenSettings};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn report_counts_all_handlers_and_retains_failure_identity_after_full_batch_cleanup() {
    let mut world = World::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut ids = Vec::new();
    for index in 0..64 {
        let marker = calls.clone();
        let clip = TweenClip::delay(1.)
            .unwrap()
            .append(acacia_tween::engine::clip_callback(move |_| {
                marker.fetch_add(1, Ordering::Relaxed);
                if index == 0 {
                    panic!("first marker");
                }
            }))
            .unwrap()
            .with(TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            })
            .unwrap();
        let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        ids.push(handle.id());
        let complete = calls.clone();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
            complete.fetch_add(1, Ordering::Relaxed);
            if index == 0 {
                panic!("first completion");
            }
        })
        .unwrap();
        let terminated = calls.clone();
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
            terminated.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    }
    TweenPlugin::advance_manual(&mut world, 1.).unwrap();
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(calls.load(Ordering::Relaxed), 192);
    assert_eq!(report.invoked, 192);
    assert_eq!(report.released, 192);
    assert_eq!(report.failures.len(), 2);
    assert!(report.failures.iter().all(|failure| failure.playback == ids[0]));
    assert_eq!(report.failures[0].message, "first marker");
    assert_eq!(report.failures[1].message, "first completion");
    assert_eq!(TweenPlugin::drain_callbacks(&mut world), Default::default());
}

#[test]
fn repeats_count_invocations_separately_from_releases_and_kill_releases_suppressed_handlers() {
    let mut world = World::new();
    for kill in [false, true] {
        let handle = acacia_tween::engine::clip_play(
            &TweenClip::delay(0.25)
                .unwrap()
                .append(acacia_tween::engine::clip_callback(|_| {}))
                .unwrap()
                .with(TweenSettings {
                    repeat: TweenRepeat::restart(3).unwrap(),
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| {}).unwrap();
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, |_, _| {}).unwrap();
        if kill {
            acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
        } else {
            acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
        }
        let report = TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(report.invoked, if kill { 1 } else { 5 });
        assert_eq!(report.released, 3);
        assert!(report.failures.is_empty());
    }
}

#[test]
fn nested_drain_defers_reentrant_work_to_the_next_epoch() {
    let mut world = World::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let next_calls = calls.clone();
    let handle = acacia_tween::engine::clip_play(
        &acacia_tween::engine::clip_callback(move |world| {
            let next_calls = next_calls.clone();
            acacia_tween::engine::handle_complete(
                &acacia_tween::engine::clip_play(
                    &acacia_tween::engine::clip_callback(move |_| {
                        next_calls.fetch_add(1, Ordering::Relaxed);
                    }),
                    world,
                )
                .unwrap(),
                world,
            )
            .unwrap();
            assert_eq!(TweenPlugin::drain_callbacks(world), Default::default());
        }),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn raw_runtime_replacement_does_not_charge_the_new_instance_for_old_dispatch() {
    use acacia_tween::runtime::TweenRuntime;
    for from_output in [false, true] {
        let mut world = World::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let next_calls = calls.clone();
        let replace = move |world: &mut World| {
            world.insert_resource(TweenRuntime::new(4));
            let next_calls = next_calls.clone();
            acacia_tween::engine::handle_complete(
                &acacia_tween::engine::clip_play(
                    &acacia_tween::engine::clip_callback(move |_| {
                        next_calls.fetch_add(1, Ordering::Relaxed);
                    }),
                    world,
                )
                .unwrap(),
                world,
            )
            .unwrap();
        };
        let clip = if from_output {
            TweenClip::to(
                acacia_tween::engine::target_output(0_f32, move |world, _| replace(world)).unwrap(),
                1.,
                1.,
                Default::default(),
            )
            .unwrap()
        } else {
            acacia_tween::engine::clip_callback(replace)
        };
        acacia_tween::engine::handle_complete(&acacia_tween::engine::clip_play(&clip, &mut world).unwrap(), &mut world)
            .unwrap();
        let report = TweenPlugin::drain_callbacks(&mut world);
        assert!(report.failures.is_empty());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 2);
        let report = TweenPlugin::drain_callbacks(&mut world);
        assert!(report.failures.is_empty());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        assert_eq!(TweenPlugin::get_statistics(&world), Default::default());
    }
}

#[test]
fn scaled_child_sequence_callbacks_fire_once_across_advances() {
    let mut world = World::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let fired = calls.clone();
    let child = TweenClip::delay(1.)
        .unwrap()
        .append(acacia_tween::engine::clip_callback(move |_| {
            fired.fetch_add(1, Ordering::Relaxed);
        }))
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap()
        .with(TweenSettings {
            time_scale: 2.,
            ..Default::default()
        })
        .unwrap();
    acacia_tween::engine::clip_play(
        &TweenClip::sequence()
            .append(child)
            .unwrap()
            .with(TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    TweenPlugin::advance_manual(&mut world, 0.6).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    TweenPlugin::advance_manual(&mut world, 0.2).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
