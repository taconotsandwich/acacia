#![cfg(feature = "dimension-3d")]

use acacia_ecs::{World, hierarchy::Parent, transform3d::LocalTransform3D};
use acacia_tween::*;
use glam::Vec3;

fn entity(world: &mut World) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    entity
}

fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn staged_failure_bursts_preserve_healthy_writes_and_recycled_roots() {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<LocalTransform3D>("Transform");
    let parent = entity(&mut world);
    TweenClip::to(
        TweenTarget::local_scale_3d(parent).unwrap(),
        Vec3::ZERO,
        1.,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let mut failed = Vec::new();
    for _ in 0..128 {
        let child = entity(&mut world);
        world.add_component(child, Parent(parent));
        let clip = TweenClip::to(
            TweenTarget::world_position_3d(child).unwrap(),
            Vec3::ONE,
            10.,
            Default::default(),
        )
        .unwrap()
        .join(
            TweenClip::to(
                TweenTarget::world_scale_3d(child).unwrap(),
                Vec3::splat(2.),
                10.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
        failed.push((clip.play(&mut world).unwrap(), clip));
    }
    let healthy = entity(&mut world);
    let completed = TweenClip::to(
        TweenTarget::local_position_3d(healthy).unwrap(),
        Vec3::X * 10.,
        1.,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    advance(&mut world, 0.);
    #[cfg(feature = "measurement")]
    measurement::take();
    advance(&mut world, 1.);
    #[cfg(feature = "measurement")]
    assert!(measurement::take().failure_checks < 128 * 16);
    assert_eq!(
        completed
            .get_snapshot(&world)
            .unwrap()
            .result
            .unwrap()
            .outcome,
        TweenOutcome::Completed
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(healthy)
            .unwrap()
            .position
            .x,
        10.
    );
    for (handle, _) in &failed {
        assert_eq!(
            handle.get_snapshot(&world).unwrap().result.unwrap().outcome,
            TweenOutcome::BindingInvalidated
        );
    }
    world.swap_events();
    assert_eq!(world.read_events::<TweenTerminated>().unwrap().len(), 130);
    TweenPlugin::drain_callbacks(&mut world);
    world
        .get_component_mut::<LocalTransform3D>(parent)
        .unwrap()
        .scale = Vec3::ONE;
    let replayed: Vec<_> = failed
        .iter()
        .map(|(_, clip)| clip.play(&mut world).unwrap())
        .collect();
    advance(&mut world, 10.);
    for (next, (old, _)) in replayed.iter().zip(&failed) {
        assert_ne!(next.id(), old.id());
        assert_eq!(
            next.get_snapshot(&world).unwrap().result.unwrap().outcome,
            TweenOutcome::Completed
        );
        assert_eq!(
            old.get_snapshot(&world).unwrap().result.unwrap().outcome,
            TweenOutcome::BindingInvalidated
        );
    }
}
