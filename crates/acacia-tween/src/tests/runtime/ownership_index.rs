use crate::{TweenClip, TweenClock, TweenPlugin, TweenTarget, TweenUpdatePhase, runtime};
use acacia_ecs::{World, transform3d::Transform3D};

fn assert_empty(world: &World) {
    let runtime = world.get_resource::<super::super::Tween>().unwrap();
    assert!(runtime.ownership.heads.is_empty());
    assert_eq!(runtime.ownership.reserved, 0);
}

#[test]
fn retirement_releases_buckets_across_entity_and_slot_reuse() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, 2).unwrap();
    for _ in 0..128 {
        let entity = world.spawn();
        world.add_component(entity, Transform3D::default());
        let handle = crate::engine::clip_play(
            &TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                acacia_core::Vector3::UNIT_X,
                1.,
                Default::default(),
            )
            .unwrap(),
            &mut world,
        )
        .unwrap();
        runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        crate::engine::handle_kill(&handle, &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert_empty(&world);
        world.despawn(entity);
    }
}

#[test]
fn a_word_keeps_its_other_writers_when_one_retires() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, 8).unwrap();
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    let play = |world: &mut World| {
        crate::engine::clip_play(
            &TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                acacia_core::Vector3::UNIT_X,
                1.,
                crate::TweenSettings {
                    conflict: crate::TweenConflictPolicy::Coexist,
                    ..Default::default()
                },
            )
            .unwrap(),
            world,
        )
        .unwrap()
    };
    let handles = [play(&mut world), play(&mut world), play(&mut world)];
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    // Middle, then head, then the last writer, exercising each unlink path.
    for index in [1, 2, 0] {
        crate::engine::handle_kill(&handles[index], &mut world).unwrap();
    }
    TweenPlugin::drain_callbacks(&mut world);
    assert_empty(&world);
}
