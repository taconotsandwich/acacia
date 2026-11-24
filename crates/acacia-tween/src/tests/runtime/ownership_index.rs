
use crate::{TweenClip, TweenClock, TweenPlugin, TweenTarget, TweenUpdatePhase, runtime};
use acacia_ecs::{World, transform3d::LocalTransform3D};

fn assert_empty(world: &World) {
    let runtime = world.get_resource::<super::super::TweenRuntime>().unwrap();
    assert!(runtime.ownership.heads.is_empty());
    assert_eq!(runtime.ownership.reserved, 0);
}

#[test]
fn retirement_releases_buckets_across_entity_and_slot_reuse() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(&mut world, 2).unwrap();
    for _ in 0..128 {
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::default());
        let handle = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            glam::Vec3::X,
            1.,
            Default::default(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
        handle.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert_empty(&world);
        world.despawn(entity);
    }
}

#[test]
fn a_word_keeps_its_other_writers_when_one_retires() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(&mut world, 8).unwrap();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    let play = |world: &mut World| {
        TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            glam::Vec3::X,
            1.,
            crate::TweenSettings {
                conflict: crate::TweenConflictPolicy::Coexist,
                ..Default::default()
            },
        )
        .unwrap()
        .play(world)
        .unwrap()
    };
    let handles = [play(&mut world), play(&mut world), play(&mut world)];
    runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    // Middle, then head, then the last writer, exercising each unlink path.
    for index in [1, 2, 0] {
        handles[index].kill(&mut world).unwrap();
    }
    TweenPlugin::drain_callbacks(&mut world);
    assert_empty(&world);
}
