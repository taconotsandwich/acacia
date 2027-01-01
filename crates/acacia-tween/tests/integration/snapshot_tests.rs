//! Regression snapshot for the tween system.

use acacia_core::Vector3;
use acacia_ecs::transform3d::Transform3D;
use acacia_ecs::world::World;
use acacia_tween::{Ease, TweenClip, TweenClock, TweenSettings, TweenTarget, TweenUpdatePhase, runtime};

#[test]
fn out_bounce_position_trace_60_ticks() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());

    acacia_tween::engine::clip_play(
        &TweenClip::from_to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::ZERO,
            Vector3::new(0.0, 10.0, 0.0),
            1.0,
            TweenSettings {
                ease: Ease::OutBounce,
                ..Default::default()
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();

    let mut trace: Vec<String> = Vec::with_capacity(60);
    for _ in 0..60 {
        runtime::advance(
            &mut world,
            f64::from(1.0f32 / 60.0),
            TweenClock::GAME,
            TweenUpdatePhase::Update,
        )
        .unwrap();
        let y = world.get_component::<Transform3D>(entity).unwrap().local_position().y;
        trace.push(format!("{:.6}", y));
    }

    insta::assert_json_snapshot!("out_bounce_position_trace_60_ticks", trace);
}
