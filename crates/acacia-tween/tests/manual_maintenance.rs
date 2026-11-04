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

fn paused_position(world: &mut World) -> (acacia_core::Entity, TweenHandle) {
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let handle = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        glam::Vec3::X,
        10.,
        Default::default(),
    )
    .unwrap()
    .play(world)
    .unwrap();
    handle.pause(world).unwrap();
    (entity, handle)
}

#[cfg(feature = "measurement")]
#[test]
fn unchanged_structure_skips_target_checks_until_something_moves() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    for _ in 0..128 {
        paused_position(&mut world);
    }
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    let metrics = measurement::take();
    assert_eq!(metrics.maintenance_roots, 256);
    assert_eq!(metrics.maintenance_checks, 0);
    world.spawn();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    assert_eq!(measurement::take().maintenance_checks, 128);
}

#[cfg(feature = "measurement")]
#[test]
fn a_new_playback_is_checked_once_without_a_structural_change() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    let clip = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        glam::Vec3::X,
        10.,
        Default::default(),
    )
    .unwrap();
    clip.play(&mut world).unwrap().pause(&mut world).unwrap();
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert_eq!(measurement::take().maintenance_checks, 1);
}

#[cfg(feature = "measurement")]
#[test]
fn rotation_targets_are_checked_on_every_pass() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    TweenClip::to(
        TweenTarget::local_rotation_3d(entity).unwrap(),
        Quat::IDENTITY,
        10.,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap()
    .pause(&mut world)
    .unwrap();
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    assert_eq!(measurement::take().maintenance_checks, 2);
}

#[test]
fn structural_changes_still_reap_paused_targets_in_other_domains() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let (destroyed, destroyed_handle) = paused_position(&mut world);
    let (stripped, stripped_handle) = paused_position(&mut world);
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert!(destroyed_handle.is_active(&world) && stripped_handle.is_active(&world));
    world.despawn(destroyed);
    world.remove_component::<LocalTransform3D>(stripped);
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert_eq!(
        reported_outcome(&mut world, &destroyed_handle),
        TweenOutcome::TargetDestroyed
    );
    assert_eq!(
        reported_outcome(&mut world, &stripped_handle),
        TweenOutcome::BindingInvalidated
    );
}

#[test]
fn a_bad_value_written_directly_is_caught_at_the_playbacks_own_step() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let (entity, handle) = paused_position(&mut world);
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    world
        .get_component_mut::<LocalTransform3D>(entity)
        .unwrap()
        .position
        .x = f32::NAN;
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert!(handle.is_active(&world));
    runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::BindingInvalidated
    );
}
