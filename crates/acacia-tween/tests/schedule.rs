#![cfg(all(feature = "dimension-3d", feature = "ffi"))]

use acacia_app::{App, Plugin, Time};
use acacia_ecs::{FixedTimestep, transform3d::LocalTransform3D};
use acacia_scripting_core::time::TimeResource;
use acacia_tween::{
    TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget, TweenUpdatePhase,
};
use glam::Vec3;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn installed_phases_use_their_own_clocks_and_plugin_install_is_idempotent() {
    let mut app = App::new();
    app.world
        .register_component::<LocalTransform3D>("LocalTransform3D");
    let mut time = Time::new();
    time.advance_seconds_before_schedule(0.25);
    app.add_resource(time);
    app.add_resource(TimeResource {
        scale: 0.5,
        ..Default::default()
    });
    app.add_resource(FixedTimestep {
        fixed_delta_secs: 0.125,
        delta_secs: 0.25,
        ..Default::default()
    });
    TweenPlugin { capacity: 8.into() }.build(&mut app);
    TweenPlugin { capacity: 8.into() }.build(&mut app);
    let mut targets = Vec::new();
    for (clock, phase) in [
        (TweenClock::Scaled, TweenUpdatePhase::Update),
        (TweenClock::Unscaled, TweenUpdatePhase::Update),
        (TweenClock::Scaled, TweenUpdatePhase::FixedUpdate),
        (TweenClock::Unscaled, TweenUpdatePhase::LateUpdate),
        (TweenClock::Manual, TweenUpdatePhase::Update),
        (TweenClock::Scaled, TweenUpdatePhase::EarlyUpdate),
        (TweenClock::Unscaled, TweenUpdatePhase::EarlyUpdate),
    ] {
        let entity = app.world.spawn();
        app.world
            .add_component(entity, LocalTransform3D::identity());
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
    for (entity, expected) in targets
        .into_iter()
        .zip([0.125, 0.25, 0.125, 0.25, 0.0, 0.125, 0.25])
    {
        assert_eq!(
            app.world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
                .x,
            expected
        );
    }
}

#[test]
fn early_update_finishes_before_the_early_callback_pump() {
    let mut app = App::new();
    let mut time = Time::new();
    time.advance_seconds_before_schedule(1.0);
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
        .on_complete(move |_| {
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
    time.advance_seconds_before_schedule(1.0);
    app.add_resource(time);
    TweenPlugin::default().build(&mut app);
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    TweenClip::delay(0.5)
        .unwrap()
        .play(&mut app.world)
        .unwrap()
        .on_complete(move |_| {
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
