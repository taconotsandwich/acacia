use acacia_app::{App, Plugin, Time};
use acacia_core::Vector3;
use acacia_ecs::{FixedTimestep, transform3d::Transform3D};
use acacia_tween::{TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget, TweenUpdatePhase};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn installed_phases_use_their_own_clocks_and_plugin_install_is_idempotent() {
    let mut app = App::new();
    app.world.register_component::<Transform3D>("Transform3D");
    let mut time = acacia_app::engine::TimeState::new().into_time();
    time.set_time_scale(0.5).unwrap();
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
        acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                Vector3::UNIT_X,
                1.0,
                TweenSettings {
                    clock,
                    update_phase: phase,
                    ..Default::default()
                },
            )
            .unwrap(),
            &mut app.world,
        )
        .unwrap();
        targets.push(entity);
    }
    app.update();
    for (entity, expected) in targets.into_iter().zip([0.125, 0.25, 0.125, 0.25, 0.0, 0.125, 0.25]) {
        assert_eq!(
            app.world
                .get_component::<Transform3D>(entity)
                .unwrap()
                .local_position()
                .x,
            expected
        );
    }
}

#[test]
fn early_update_finishes_before_the_early_callback_pump() {
    let mut app = App::new();
    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    acacia_tween::engine::handle_on_complete(
        &acacia_tween::engine::clip_play(
            &TweenClip::delay(0.5)
                .unwrap()
                .with(TweenSettings {
                    update_phase: TweenUpdatePhase::EarlyUpdate,
                    ..Default::default()
                })
                .unwrap(),
            &mut app.world,
        )
        .unwrap(),
        &mut app.world,
        move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
        },
    )
    .unwrap();
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    app.update();
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn scheduled_callbacks_dispatch_in_the_next_frame_epoch() {
    let mut app = App::new();
    let mut time = acacia_app::engine::TimeState::new().into_time();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(1.0);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    acacia_tween::engine::handle_on_complete(
        &acacia_tween::engine::clip_play(&TweenClip::delay(0.5).unwrap(), &mut app.world).unwrap(),
        &mut app.world,
        move |_| {
            observed.fetch_add(1, Ordering::Relaxed);
        },
    )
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
    let mut time = acacia_app::engine::TimeState::new().into_time();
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
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::delay(0.125)
            .unwrap()
            .append(acacia_tween::engine::clip_callback(move |_| {
                observed.fetch_add(1, Ordering::Relaxed);
            }))
            .unwrap()
            .with(TweenSettings {
                repeat: TweenRepeat::restart(16).unwrap(),
                ..Default::default()
            })
            .unwrap(),
        &mut app.world,
    )
    .unwrap();
    let unscaled = acacia_tween::engine::clip_play(
        &TweenClip::delay(1.)
            .unwrap()
            .with(TweenSettings {
                clock: TweenClock::REAL,
                ..Default::default()
            })
            .unwrap(),
        &mut app.world,
    )
    .unwrap();
    let same_domain = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut app.world).unwrap();
    app.update();
    app.update();
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&same_domain, &app.world)
            .unwrap()
            .elapsed,
        0.
    );
    assert!(acacia_tween::engine::handle_is_active(&handle, &app.world));
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &app.world)
            .unwrap()
            .elapsed,
        0.
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(!acacia_tween::engine::handle_is_active(&unscaled, &app.world));
    acacia_app::engine::TimeState::of_mut(&mut app.world.get_resource_mut::<Time>().unwrap())
        .advance_seconds_before_schedule(0.125);
    app.update();
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &app.world)
            .unwrap()
            .elapsed,
        0.125
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&same_domain, &app.world)
            .unwrap()
            .elapsed,
        0.125
    );
    for _ in 1..16 {
        app.update();
    }
    TweenPlugin::drain_callbacks(&mut app.world);
    assert!(!acacia_tween::engine::handle_is_active(&handle, &app.world));
    assert_eq!(calls.load(Ordering::Relaxed), 16);
    assert_eq!(TweenPlugin::get_statistics(&app.world).reserved_callbacks, 0);
}

#[test]
fn handle_time_scale_uses_the_shared_float_contract_without_moving_the_playhead() {
    let mut world = acacia_ecs::World::new();
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::delay(1.)
            .unwrap()
            .with(TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let scale: f32 = 0.1;
    acacia_tween::engine::handle_set_time_scale(&handle, &mut world, scale).unwrap();
    TweenPlugin::advance_manual(&mut world, 5.).unwrap();
    let elapsed = 5. * f64::from(scale);
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world)
            .unwrap()
            .elapsed,
        elapsed
    );
    acacia_tween::engine::handle_set_time_scale(&handle, &mut world, 0.).unwrap();
    TweenPlugin::advance_manual(&mut world, 10.).unwrap();
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world)
            .unwrap()
            .elapsed,
        elapsed
    );
    assert_eq!(
        acacia_tween::engine::handle_set_time_scale(&handle, &mut world, f32::INFINITY),
        Err(acacia_tween::TweenError::InvalidTime)
    );
    acacia_tween::engine::handle_set_time_scale(&handle, &mut world, 2.).unwrap();
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world)
            .unwrap()
            .elapsed,
        elapsed
    );
    TweenPlugin::advance_manual(&mut world, 0.25).unwrap();
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
}

#[test]
fn the_clock_named_manual_is_the_manual_clock() {
    assert_eq!(TweenClock::named("manual"), Ok(TweenClock::Manual));
    assert_eq!(TweenClock::named("game"), Ok(TweenClock::GAME));
    assert_eq!(TweenClock::named("real"), Ok(TweenClock::REAL));
    assert!(TweenClock::named(" manual").is_err());
}

#[test]
fn custom_clocks_advance_independently_when_game_clock_is_frozen() {
    let mut app = App::new();
    let mut time = acacia_app::engine::TimeState::new().into_time();
    let cutscene_clock = TweenClock::named("cutscene").unwrap();
    let cutscene_id = cutscene_clock.clock_id().unwrap();
    time.add_clock(cutscene_id).unwrap();
    time.set_clock_scale(cutscene_id, 2.0).unwrap();
    time.set_time_scale(0.0).unwrap();
    acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.25);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);

    let game = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut app.world).unwrap();
    let real = acacia_tween::engine::clip_play(
        &TweenClip::delay(1.)
            .unwrap()
            .with(TweenSettings {
                clock: TweenClock::REAL,
                ..Default::default()
            })
            .unwrap(),
        &mut app.world,
    )
    .unwrap();
    let cutscene = acacia_tween::engine::clip_play(
        &TweenClip::delay(2.)
            .unwrap()
            .with(TweenSettings {
                clock: cutscene_clock,
                ..Default::default()
            })
            .unwrap(),
        &mut app.world,
    )
    .unwrap();

    app.update();
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&game, &app.world)
            .unwrap()
            .elapsed,
        0.0
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&real, &app.world)
            .unwrap()
            .elapsed,
        0.25
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&cutscene, &app.world)
            .unwrap()
            .elapsed,
        0.5
    );

    // Pause custom clock without disturbing "real".
    {
        let mut t = app.world.get_resource_mut::<Time>().unwrap();
        t.set_clock_paused(cutscene_id, true).unwrap();
        acacia_app::engine::TimeState::of_mut(&mut t).advance_seconds_before_schedule(0.25);
    }
    app.update();
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&game, &app.world)
            .unwrap()
            .elapsed,
        0.0
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&real, &app.world)
            .unwrap()
            .elapsed,
        0.5
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&cutscene, &app.world)
            .unwrap()
            .elapsed,
        0.5
    );
}
