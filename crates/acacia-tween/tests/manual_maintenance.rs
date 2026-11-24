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
    // The second pass has nothing to recheck.
    assert_eq!(metrics.maintenance_roots, 128);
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
    assert_eq!(metrics.maintenance_roots, 0);
    assert_eq!(metrics.target_checks, 0);
    world.spawn();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    assert_eq!(measurement::take().target_checks, 128);
}

#[cfg(feature = "measurement")]
#[test]
fn a_new_playback_is_not_checked_again_without_a_structural_change() {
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
    assert_eq!(measurement::take().target_checks, 0);
    world.spawn();
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert_eq!(measurement::take().target_checks, 1);
}

#[cfg(feature = "measurement")]
fn paused_rotation(world: &mut World) -> acacia_core::Entity {
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    TweenClip::to(
        TweenTarget::local_rotation_3d(entity).unwrap(),
        Quat::IDENTITY,
        10.,
        Default::default(),
    )
    .unwrap()
    .play(world)
    .unwrap()
    .pause(world)
    .unwrap();
    entity
}

#[cfg(feature = "measurement")]
#[test]
fn rotation_targets_skip_checks_while_nothing_writes_a_field() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    paused_rotation(&mut world);
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    assert_eq!(measurement::take().target_checks, 0);
}

#[cfg(feature = "measurement")]
#[test]
fn rotation_targets_are_checked_on_every_pass_while_a_tween_writes_a_field() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = paused_rotation(&mut world);
    let w = TweenBinding::register_native::<LocalTransform3D>(
        &mut world,
        "rotation.w",
        (core::mem::offset_of!(LocalTransform3D, rotation) + 12) as u32,
        |value| value.rotation.w,
        |value, w| value.rotation.w = w,
    )
    .unwrap();
    TweenClip::to(
        TweenTarget::component(entity, w).unwrap(),
        1.,
        10.,
        TweenSettings {
            conflict: TweenConflictPolicy::Coexist,
            ..Default::default()
        },
    )
    .unwrap()
    .play(&mut world)
    .unwrap()
    .pause(&mut world)
    .unwrap();
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    // The field writer itself is numeric, so neither pass checks it.
    assert_eq!(measurement::take().target_checks, 2);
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

fn write_nan(world: &mut World, entity: acacia_core::Entity) {
    world
        .get_component_mut::<LocalTransform3D>(entity)
        .unwrap()
        .position
        .x = f32::NAN;
}

#[test]
fn a_running_playback_overwrites_a_bad_value_written_directly() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let (entity, handle) = paused_position(&mut world);
    handle.resume(&mut world).unwrap();
    let tick = |world: &mut World| {
        runtime::advance(world, 1., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    };
    tick(&mut world);
    write_nan(&mut world, entity);
    tick(&mut world);
    assert!(handle.is_active(&world));
    let position = world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position;
    assert!((position.x - 0.2).abs() < 1e-5);
}

#[test]
fn a_paused_playback_notices_a_bad_value_only_after_a_structural_change() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let (entity, handle) = paused_position(&mut world);
    let tick = |world: &mut World| {
        runtime::advance(world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    };
    tick(&mut world);
    write_nan(&mut world, entity);
    tick(&mut world);
    assert!(handle.is_active(&world));
    world.spawn();
    tick(&mut world);
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::BindingInvalidated
    );
}

#[cfg(feature = "measurement")]
#[test]
fn a_step_skips_target_checks_while_structure_is_unchanged() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    for _ in 0..16 {
        paused_position(&mut world).1.resume(&mut world).unwrap();
    }
    let tick = |world: &mut World| {
        runtime::advance(world, 0.1, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    };
    tick(&mut world);
    measurement::take();
    tick(&mut world);
    assert_eq!(measurement::take().target_checks, 0);
}
