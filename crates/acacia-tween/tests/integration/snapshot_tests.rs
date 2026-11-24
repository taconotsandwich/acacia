//! Regression snapshot for the tween system (see spec 7f §10.3).

use acacia_ecs::transform3d::LocalTransform3D;
use acacia_ecs::world::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenSettings, TweenTarget, TweenUpdatePhase, ease::EaseKind, runtime,
};
use glam::Vec3;

#[test]
fn out_bounce_position_trace_60_ticks() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());

    TweenClip::from_to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::ZERO,
        Vec3::new(0.0, 10.0, 0.0),
        1.0,
        TweenSettings {
            ease: EaseKind::OutBounce.into(),
            ..Default::default()
        },
    )
    .unwrap()
    .play(&mut world)
    .unwrap();

    let mut trace: Vec<String> = Vec::with_capacity(60);
    for _ in 0..60 {
        runtime::advance(
            &mut world,
            f64::from(1.0f32 / 60.0),
            TweenClock::Scaled,
            TweenUpdatePhase::Update,
        )
        .unwrap();
        let y = world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .y;
        trace.push(format!("{:.6}", y));
    }

    insta::assert_json_snapshot!("out_bounce_position_trace_60_ticks", trace);
}
