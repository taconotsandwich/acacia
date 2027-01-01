use super::outcomes::reported_outcome;
use acacia_core::Vector3;
use acacia_ecs::{World, hierarchy::Parent, transform3d::Transform3D};
use acacia_tween::*;

fn entity(world: &mut World) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    entity
}

fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn staged_failure_bursts_preserve_healthy_writes_and_recycled_roots() {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Transform3D>("Transform");
    let parent = entity(&mut world);
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_scale_3d(parent).unwrap(),
            Vector3::ZERO,
            1.,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let mut failed = Vec::new();
    for _ in 0..128 {
        let child = entity(&mut world);
        world.add_component(child, Parent(parent));
        let clip = TweenClip::to(
            TweenTarget::world_position_3d(child).unwrap(),
            Vector3::ONE,
            10.,
            Default::default(),
        )
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::world_scale_3d(child).unwrap(),
                Vector3::splat(2.),
                10.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
        failed.push((acacia_tween::engine::clip_play(&clip, &mut world).unwrap(), clip));
    }
    let healthy = entity(&mut world);
    let completed = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(healthy).unwrap(),
            Vector3::UNIT_X * 10.,
            1.,
            Default::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    advance(&mut world, 0.);
    #[cfg(feature = "measurement")]
    measurement::take();
    advance(&mut world, 1.);
    #[cfg(feature = "measurement")]
    assert!(measurement::take().failure_checks < 128 * 16);
    world.swap_events();
    assert_eq!(world.read_events::<TweenTerminated>().unwrap().len(), 130);
    assert_eq!(reported_outcome(&mut world, &completed), TweenOutcome::Completed);
    assert_eq!(
        world.get_component::<Transform3D>(healthy).unwrap().local_position().x,
        10.
    );
    for (handle, _) in &failed {
        assert_eq!(reported_outcome(&mut world, handle), TweenOutcome::BindingInvalidated);
    }
    TweenPlugin::drain_callbacks(&mut world);
    world
        .get_component_mut::<Transform3D>(parent)
        .unwrap()
        .set_local_scale(Vector3::ONE);
    let replayed: Vec<_> = failed
        .iter()
        .map(|(_, clip)| acacia_tween::engine::clip_play(clip, &mut world).unwrap())
        .collect();
    advance(&mut world, 10.);
    for (next, (old, _)) in replayed.iter().zip(&failed) {
        assert_ne!(next.id(), old.id());
        assert_eq!(reported_outcome(&mut world, next), TweenOutcome::Completed);
        assert_eq!(reported_outcome(&mut world, old), TweenOutcome::BindingInvalidated);
    }
}
