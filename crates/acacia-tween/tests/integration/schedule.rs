use acacia_app::{App, Plugin, Time};
use acacia_ecs::{FixedTimestep, transform3d::Transform3D};
use acacia_tween::{TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget, TweenUpdatePhase};
use glam::Vec3;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn installed_phases_use_their_own_clocks_and_plugin_install_is_idempotent() {
    let mut app = App::new();
    app.world.register_component::<Transform3D>("Transform3D");
    let mut time = Time::new();
    time.set_scale(0.5).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.25);
    app.add_resource(time);
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 0.125,
        // FixedTimestep accumulates from the scaled "game" clock (0.25 * 0.5 = 0.125).
        delta_secs: 0.125,
        ..Default::default()
    });
    TweenPlugin { capacity: 8.into() }.build(&mut app);
    TweenPlugin { capacity: 8.into() }.build(&mut app);
    let mut targets = Vec::new();
    for (clock, phase) in [
        (TweenClock::GAME, TweenUpdatePhase::Update),
        (TweenClock::REAL, TweenUpdatePhase::Update),
        (TweenClock::GAME, TweenUpdatePhase::FixedUpdate),
        (TweenClock::REAL, TweenUpdatePhase::LateUpdate),
        (TweenClock::Manual, TweenUpdatePhase::Update),
        (TweenClock::GAME, TweenUpdatePhase::EarlyUpdate),
        (TweenClock::REAL, TweenUpdatePhase::EarlyUpdate),
    ] {
        let entity = app.world.spawn();
        app.world.add_component(entity, Transform3D::identity());
        TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vec3::X,
            1.0,
            TweenSettings {
                clock,
                update_phase: phase,
                ..Default::default()
            },
        )
        .unwrap()
        .play(&mut app.world)
        .unwrap();
        targets.push(entity);
    }
    app.update();
    for (entity, expected) in targets.into_iter().zip([0.125, 0.25, 0.125, 0.25, 0.0, 0.125, 0.25]) {
        assert_eq!(
            app.world.get_component::<Transform3D>(entity).unwrap().position.x,
            expected
        );
    }
}

#[test]
fn early_update_finishes_before_the_early_callback_pump() {
    let mut app = App::new();
    let mut time = Time::new();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    TweenClip::delay(0.5)
        .unwrap()
        .with(TweenSettings {
            update_phase: TweenUpdatePhase::EarlyUpdate,
            ..Default::default()
        })
        .unwrap()
        .play(&mut app.world)
        .unwrap()
        .on_complete(&mut app.world, move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn scheduled_callbacks_dispatch_in_the_next_frame_epoch() {
    let mut app = App::new();
    let mut time = Time::new();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    TweenClip::delay(0.5)
        .unwrap()
        .play(&mut app.world)
        .unwrap()
        .on_complete(&mut app.world, move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn automatic_capacity_rejection_preserves_state_and_allows_retry() {
    use acacia_tween::{TweenCapacity, TweenRepeat};
    let mut app = App::new();
    let mut time = Time::new();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(2.);
    app.add_resource(time);
    TweenPlugin {
        capacity: TweenCapacity {
            tweens: 2,
            sequences: 1,
            timeline_nodes: 5,
            callbacks: 1,
            pending_notifications: 8,
        },
    }
    .build(&mut app);
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let handle = TweenClip::delay(0.125)
        .unwrap()
        .append(TweenClip::callback(move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
        }))
        .unwrap()
        .with(TweenSettings {
            repeat: TweenRepeat::restart(16).unwrap(),
            ..Default::default()
        })
        .unwrap()
        .play(&mut app.world)
        .unwrap();
    let unscaled = TweenClip::delay(1.)
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::REAL,
            ..Default::default()
        })
        .unwrap()
        .play(&mut app.world)
        .unwrap();
    let same_domain = TweenClip::delay(1.).unwrap().play(&mut app.world).unwrap();
    app.update();
    app.update();
    assert_eq!(same_domain.get_snapshot(&app.world).unwrap().elapsed, 0.);
    assert!(handle.is_active(&app.world));
    assert_eq!(handle.get_snapshot(&app.world).unwrap().elapsed, 0.);
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(!unscaled.is_active(&app.world));
    acacia_app::engine::TimeState::of_mut(app.world.get_resource_mut::<Time>().unwrap())
        .advance_seconds_before_schedule(0.125);
    app.update();
    assert_eq!(handle.get_snapshot(&app.world).unwrap().elapsed, 0.125);
    assert_eq!(same_domain.get_snapshot(&app.world).unwrap().elapsed, 0.125);
    for _ in 1..16 {
        app.update();
    }
    TweenPlugin::drain_callbacks(&mut app.world);
    assert!(!handle.is_active(&app.world));
    assert_eq!(calls.load(Ordering::Relaxed), 16);
    assert_eq!(TweenPlugin::get_statistics(&app.world).reserved_callbacks, 0);
}

#[test]
fn handle_time_scale_uses_the_shared_float_contract_without_moving_the_playhead() {
    let mut world = acacia_ecs::World::new();
    let handle = TweenClip::delay(1.)
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::Manual,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    let scale: f32 = 0.1;
    handle.set_time_scale(&mut world, scale).unwrap();
    TweenPlugin::advance_manual(&mut world, 5.).unwrap();
    let elapsed = 5. * f64::from(scale);
    assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, elapsed);
    handle.set_time_scale(&mut world, 0.).unwrap();
    TweenPlugin::advance_manual(&mut world, 10.).unwrap();
    assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, elapsed);
    assert_eq!(
        handle.set_time_scale(&mut world, f32::INFINITY),
        Err(acacia_tween::TweenError::InvalidTime)
    );
    handle.set_time_scale(&mut world, 2.).unwrap();
    assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, elapsed);
    TweenPlugin::advance_manual(&mut world, 0.25).unwrap();
    assert!(!handle.is_active(&world));
}

#[test]
fn custom_clocks_advance_independently_when_game_clock_is_frozen() {
    let mut app = App::new();
    let mut time = Time::new();
    let cutscene_clock = TweenClock::named("cutscene").unwrap();
    let cutscene_id = cutscene_clock.clock_id().unwrap();
    time.add_clock(cutscene_id).unwrap();
    time.set_clock_scale(cutscene_id, 2.0).unwrap();
    time.set_scale(0.0).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.25);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);

    let game = TweenClip::delay(1.).unwrap().play(&mut app.world).unwrap();
    let real = TweenClip::delay(1.)
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::REAL,
            ..Default::default()
        })
        .unwrap()
        .play(&mut app.world)
        .unwrap();
    let cutscene = TweenClip::delay(2.)
        .unwrap()
        .with(TweenSettings {
            clock: cutscene_clock,
            ..Default::default()
        })
        .unwrap()
        .play(&mut app.world)
        .unwrap();

    app.update();
    assert_eq!(game.get_snapshot(&app.world).unwrap().elapsed, 0.0);
    assert_eq!(real.get_snapshot(&app.world).unwrap().elapsed, 0.25);
    assert_eq!(cutscene.get_snapshot(&app.world).unwrap().elapsed, 0.5);

    // Pause custom clock without disturbing "real".
    {
        let t = app.world.get_resource_mut::<Time>().unwrap();
        t.set_clock_paused(cutscene_id, true).unwrap();
        acacia_app::engine::TimeState::of_mut(t).advance_seconds_before_schedule(0.25);
    }
    app.update();
    assert_eq!(game.get_snapshot(&app.world).unwrap().elapsed, 0.0);
    assert_eq!(real.get_snapshot(&app.world).unwrap().elapsed, 0.5);
    assert_eq!(cutscene.get_snapshot(&app.world).unwrap().elapsed, 0.5);
}
