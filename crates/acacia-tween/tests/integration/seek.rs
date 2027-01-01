use super::outcomes::reported_outcome;
use acacia_core::Vector3;
use acacia_ecs::{transform3d::Transform3D, world::World};
use acacia_tween::{TweenClip, TweenClock, TweenOutcome, TweenSettings, TweenTarget, TweenUpdatePhase, runtime};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[test]
fn silent_seek_preserves_liveness_and_never_rearms_old_markers() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let markers = Arc::new(AtomicUsize::new(0));
    let captured = markers.clone();
    let completes = Arc::new(AtomicUsize::new(0));
    let clip = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::UNIT_X * 20.0,
        2.0,
        TweenSettings::default(),
    )
    .unwrap()
    .insert(
        0.5,
        acacia_tween::engine::clip_callback(move |_| {
            captured.fetch_add(1, Ordering::Relaxed);
        }),
    )
    .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    let captured = completes.clone();
    acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
        captured.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    runtime::advance(&mut world, 0.75, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(markers.load(Ordering::Relaxed), 1);
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.25).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position().x,
        2.5
    );
    runtime::advance(&mut world, 0.5, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(markers.load(Ordering::Relaxed), 1);
    acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
    acacia_tween::engine::handle_set_progress(&handle, &mut world, 1.0).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position().x,
        20.0
    );
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(completes.load(Ordering::Relaxed), 0);
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.0).unwrap();
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(markers.load(Ordering::Relaxed), 1);
    assert_eq!(completes.load(Ordering::Relaxed), 1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
}
