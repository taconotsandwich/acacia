use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenPlaybackState as State, TweenPlugin, TweenRepeat,
    TweenSettings, TweenSnapshot, TweenUpdatePhase, runtime,
};

fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Manual, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn snapshots_follow_pending_delay_pause_and_reverse_legs() {
    for repeat in [
        TweenRepeat::yoyo(2).unwrap(),
        TweenRepeat::rewind(2).unwrap(),
    ] {
        let mut world = World::new();
        let handle = TweenClip::delay(1.)
            .unwrap()
            .with(TweenSettings {
                delay: 0.5,
                repeat,
                clock: TweenClock::Manual,
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
        assert_eq!(handle.get_snapshot().unwrap().state, State::Pending);
        handle.pause(&mut world).unwrap();
        advance(&mut world, 10.);
        assert_eq!(handle.get_snapshot().unwrap().state, State::Paused);
        assert_eq!(handle.get_snapshot().unwrap().elapsed, 0.);
        handle.resume(&mut world).unwrap();
        assert_eq!(handle.get_snapshot().unwrap().state, State::Pending);
        advance(&mut world, 0.25);
        let delayed = handle.get_snapshot().unwrap();
        assert_eq!(delayed.state, State::Delayed);
        assert_eq!(delayed.cycle_progress, 0.);
        assert_eq!(delayed.completed_cycles, 0);
        advance(&mut world, 1.5);
        let reverse = handle.get_snapshot().unwrap();
        assert_eq!(reverse.state, State::Playing);
        assert_eq!(reverse.cycle_progress, 0.25);
        assert!(reverse.is_reversing);
        assert_eq!(reverse.completed_cycles, 1);
        assert_eq!(reverse.total_progress(), Some(1.75 / 4.5));
        handle.seek(&mut world, 4.5).unwrap();
        let endpoint = handle.get_snapshot().unwrap();
        assert!(handle.is_active());
        assert_eq!(endpoint.cycle_progress, 1.);
        assert_eq!(endpoint.completed_cycles, 4);
        assert!(endpoint.is_reversing);
        assert_eq!(endpoint.total_progress(), Some(1.));
        advance(&mut world, 0.);
        assert_eq!(handle.get_snapshot().unwrap().state, State::Terminated);
    }
}

#[test]
fn infinite_and_unstarted_zero_duration_have_unambiguous_progress() {
    let mut world = World::new();
    let infinite = TweenClip::delay(1.)
        .unwrap()
        .with(TweenSettings {
            repeat: TweenRepeat::forever(TweenCycleMode::Yoyo),
            clock: TweenClock::Manual,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    advance(&mut world, 3.5);
    let snapshot = infinite.get_snapshot().unwrap();
    assert_eq!(snapshot.total_progress(), None);
    assert_eq!(snapshot.cycle_progress, 0.5);
    assert!(snapshot.is_reversing);
    let zero = TweenClip::delay(0.).unwrap().play(&mut world).unwrap();
    zero.pause(&mut world).unwrap();
    let snapshot = zero.get_snapshot().unwrap();
    assert_eq!(snapshot.completed_cycles, 0);
    assert_eq!(snapshot.cycle_progress, 0.);
    assert_eq!(snapshot.total_progress(), Some(0.));
    zero.complete(&mut world).unwrap();
    let snapshot = zero.get_snapshot().unwrap();
    assert_eq!(snapshot.completed_cycles, 1);
    assert_eq!(snapshot.total_progress(), Some(1.));
}

#[test]
fn copying_snapshots_observes_only_live_roots_and_preserves_unused_storage() {
    let mut world = World::new();
    let mut output = [TweenSnapshot::default(); 4];
    assert_eq!(TweenPlugin::copy_snapshots(&world, &mut output), 0);
    let first = TweenClip::delay(1.).unwrap().play(&mut world).unwrap();
    let second = TweenClip::delay(1.)
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap()
        .play(&mut world)
        .unwrap();
    assert_eq!(TweenPlugin::copy_snapshots(&world, &mut []), 0);
    assert_eq!(TweenPlugin::copy_snapshots(&world, &mut output[..1]), 1);
    assert_eq!(output[0].id, first.id());
    assert_eq!(TweenPlugin::copy_snapshots(&world, &mut output), 2);
    assert_eq!(output[1].id, second.id());
    assert_eq!(output[2], TweenSnapshot::default());
    first.kill(&mut world).unwrap();
    assert_eq!(TweenPlugin::copy_snapshots(&world, &mut output), 1);
    assert_eq!(output[0].id, second.id());
    TweenPlugin::reset(&mut world);
    assert_eq!(TweenPlugin::copy_snapshots(&world, &mut output), 0);
}
