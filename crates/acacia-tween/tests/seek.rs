#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_ecs::{transform3d::LocalTransform3D, world::World};
use acacia_tween::{
    TweenClip, TweenClock, TweenOutcome, TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};
use glam::Vec3;
use outcomes::reported_outcome;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn silent_seek_preserves_liveness_and_never_rearms_old_markers() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let markers = Arc::new(AtomicUsize::new(0));
    let captured = markers.clone();
    let completes = Arc::new(AtomicUsize::new(0));
    let clip = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::X * 20.0,
        2.0,
        TweenSettings::default(),
    )
    .unwrap()
    .insert(
        0.5,
        TweenClip::callback(move |_| {
            captured.fetch_add(1, Ordering::Relaxed);
        }),
    )
    .unwrap();
    let handle = clip.play(&mut world).unwrap();
    let captured = completes.clone();
    handle
        .on_complete(&mut world, move |_| {
            captured.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
    runtime::advance(
        &mut world,
        0.75,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(markers.load(Ordering::Relaxed), 1);
    handle.seek(&mut world, 0.25).unwrap();
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        2.5
    );
    runtime::advance(
        &mut world,
        0.5,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(markers.load(Ordering::Relaxed), 1);
    handle.pause(&mut world).unwrap();
    handle.set_progress(&mut world, 1.0).unwrap();
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        20.0
    );
    assert!(handle.is_active(&world));
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(completes.load(Ordering::Relaxed), 0);
    handle.seek(&mut world, 0.0).unwrap();
    handle.complete(&mut world).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(markers.load(Ordering::Relaxed), 1);
    assert_eq!(completes.load(Ordering::Relaxed), 1);
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::Completed
    );
}
