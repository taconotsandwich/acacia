//! Regression snapshot for the tween system (see spec 7f §10.3).

use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_tween::completion::{CompletionTable, TweenCompleted};
use acacia_tween::ease::EaseKind;
use acacia_tween::pool::{LoopMode, TweenData, TweenPool, TweenState, TweenValue};
use acacia_tween::property::TweenProperty;
use acacia_tween::system::tween_system_tick;
use glam::Vec3;

#[test]
fn out_bounce_position_trace_60_ticks() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(TweenPool::new(4));
    world.insert_resource(CompletionTable::new(2));
    world.register_event::<TweenCompleted>();

    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    let ease = EaseKind::OutBounce;
    let tween = TweenData {
        entity,
        property: TweenProperty::Position,
        value_from: TweenValue {
            vec3_val: Vec3::ZERO,
        },
        value_to: TweenValue {
            vec3_val: Vec3::new(0.0, 10.0, 0.0),
        },
        elapsed: 0.0,
        duration: 1.0,
        ease_fn: ease.func(),
        ease_kind: ease,
        loop_mode: LoopMode::Once,
        loop_count: 0,
        delay: 0.0,
        completion: u32::MAX,
        state: TweenState::Active,
    };
    let id = world.resource_mut::<TweenPool>().alloc(tween);
    assert!(id.is_valid());

    let mut trace: Vec<String> = Vec::with_capacity(60);
    for _ in 0..60 {
        tween_system_tick(&mut world, 1.0 / 60.0);
        let y = world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .y;
        trace.push(format!("{:.6}", y));
    }

    insta::assert_json_snapshot!("out_bounce_position_trace_60_ticks", trace);
}
