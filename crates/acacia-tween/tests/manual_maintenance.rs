#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::*;
use glam::Quat;
use outcomes::reported_outcome;

#[test]
fn manual_phases_reap_targets_invalidated_by_earlier_writes() {
    for phase in [TweenUpdatePhase::EarlyUpdate, TweenUpdatePhase::LateUpdate] {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("Transform");
        let w = TweenBinding::register_native::<LocalTransform3D>(
            &mut world,
            "rotation.w",
            (core::mem::offset_of!(LocalTransform3D, rotation) + 12) as u32,
            |value| value.rotation.w,
            |value, w| value.rotation.w = w,
        )
        .unwrap();
        let mut paused = Vec::new();
        for clock in [TweenClock::Manual, TweenClock::Scaled, TweenClock::Unscaled] {
            let entity = world.spawn();
            world.add_component(entity, LocalTransform3D::identity());
            let handle = TweenClip::to(
                TweenTarget::local_rotation_3d(entity).unwrap(),
                Quat::IDENTITY,
                10.,
                TweenSettings {
                    clock,
                    ..Default::default()
                },
            )
            .unwrap()
            .play(&mut world)
            .unwrap();
            handle.pause(&mut world).unwrap();
            paused.push(handle);
            TweenClip::to(
                TweenTarget::component(entity, w.clone()).unwrap(),
                0.,
                1.,
                TweenSettings {
                    clock: TweenClock::Manual,
                    update_phase: phase,
                    conflict: TweenConflictPolicy::Coexist,
                    ..Default::default()
                },
            )
            .unwrap()
            .play(&mut world)
            .unwrap();
        }
        TweenPlugin::advance_manual(&mut world, 1.).unwrap();
        for handle in paused {
            assert_eq!(
                reported_outcome(&mut world, &handle),
                TweenOutcome::BindingInvalidated
            );
        }
    }
}

#[cfg(feature = "measurement")]
#[test]
fn a_manual_epoch_bounds_global_inspection_independently_of_phase_count() {
    let mut world = World::new();
    for _ in 0..128 {
        TweenClip::delay(10.)
            .unwrap()
            .play(&mut world)
            .unwrap()
            .pause(&mut world)
            .unwrap();
    }
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    let metrics = measurement::take();
    assert_eq!(
        metrics.stages[measurement::Stage::Maintenance as usize].calls,
        2
    );
    assert_eq!(
        metrics.stages[measurement::Stage::Preflight as usize].calls,
        1
    );
    assert_eq!(metrics.maintenance_roots, 256);
}
