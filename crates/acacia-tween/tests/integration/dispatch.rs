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
            .append(TweenClip::callback(move |_| {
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
        let handle = clip.play(&mut world).unwrap();
        ids.push(handle.id());
        let complete = calls.clone();
        handle
            .on_complete(&mut world, move |_| {
                complete.fetch_add(1, Ordering::Relaxed);
                if index == 0 {
                    panic!("first completion");
                }
            })
            .unwrap();
        let terminated = calls.clone();
        handle
            .on_terminated(&mut world, move |_, _| {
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
        let handle = TweenClip::delay(0.25)
            .unwrap()
            .append(TweenClip::callback(|_| {}))
            .unwrap()
            .with(TweenSettings {
                repeat: TweenRepeat::restart(3).unwrap(),
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
        handle.on_complete(&mut world, |_| {}).unwrap();
        handle.on_terminated(&mut world, |_, _| {}).unwrap();
        if kill {
            handle.kill(&mut world).unwrap();
        } else {
            handle.complete(&mut world).unwrap();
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
    let handle = TweenClip::callback(move |world| {
        let next_calls = next_calls.clone();
        TweenClip::callback(move |_| {
            next_calls.fetch_add(1, Ordering::Relaxed);
        })
        .play(world)
        .unwrap()
        .complete(world)
        .unwrap();
        assert_eq!(TweenPlugin::drain_callbacks(world), Default::default());
    })
    .play(&mut world)
    .unwrap();
    handle.complete(&mut world).unwrap();
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn raw_runtime_replacement_does_not_charge_the_new_instance_for_old_dispatch() {
    use acacia_tween::{TweenTarget, runtime::TweenRuntime};
    for from_output in [false, true] {
        let mut world = World::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let next_calls = calls.clone();
        let replace = move |world: &mut World| {
            world.insert_resource(TweenRuntime::new(4));
            let next_calls = next_calls.clone();
            TweenClip::callback(move |_| {
                next_calls.fetch_add(1, Ordering::Relaxed);
            })
            .play(world)
            .unwrap()
            .complete(world)
            .unwrap();
        };
        let clip = if from_output {
            TweenClip::to(
                TweenTarget::output(0_f32, move |world, _| replace(world)).unwrap(),
                1.,
                1.,
                Default::default(),
            )
            .unwrap()
        } else {
            TweenClip::callback(replace)
        };
        clip.play(&mut world).unwrap().complete(&mut world).unwrap();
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
        .append(TweenClip::callback(move |_| {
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
    TweenClip::sequence()
        .append(child)
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::Manual,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    TweenPlugin::advance_manual(&mut world, 0.6).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    TweenPlugin::advance_manual(&mut world, 0.2).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}
