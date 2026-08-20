use super::*;
use crate::ease::EaseKind;
use crate::pool::TweenData;
use acacia_ecs::transform2d::LocalTransform2D;
use glam::{Vec2, Vec3};

/// A zero-duration tween run through the exclusive entry point exercises the
/// `duration <= 0.0` branch (instant `t = 1.0`) and completes immediately.
/// No `Time` resource is present, so the exclusive entry defaults delta to 0.
#[test]
fn zero_duration_tween_completes_via_exclusive_entry() {
    let mut world = World::new();
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let e = world.spawn();
    world.add_component(
        e,
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let mut pool = TweenPool::new(4);
    pool.alloc(TweenData {
        entity: e,
        property: TweenProperty::Position,
        value_from: TweenValue::Vec3(Vec3::ZERO),
        value_to: TweenValue::Vec3(Vec3::new(1.0, 2.0, 0.0)),
        elapsed: 0.0,
        duration: 0.0,
        ease_fn: EaseKind::Linear.func(),
        ease_kind: EaseKind::Linear,
        loop_mode: LoopMode::Once,
        loop_count: 0,
        delay: 0.0,
        completion: u32::MAX,
        state: TweenState::Active,
    });
    world.insert_resource(pool);

    tween_system_exclusive(&mut world);

    // The zero-duration tween jumped to t = 1.0, wrote, and was freed.
    let pool = world.get_resource::<TweenPool>().unwrap();
    assert_eq!(pool.live_count(), 0);
    let lt = world.get_component::<LocalTransform2D>(e).unwrap();
    assert!((lt.position.x - 1.0).abs() < 1e-6);
}
