use super::outcomes::reported_outcome;
use acacia_core::Quaternion;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::*;

#[test]
fn manual_phases_reap_targets_invalidated_by_earlier_writes() {
    for phase in [TweenUpdatePhase::EarlyUpdate, TweenUpdatePhase::LateUpdate] {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        let w = acacia_tween::engine::binding_register_native::<_, Transform3D>(
            &mut world,
            "rotation.w",
            (acacia_ecs::engine::TRANSFORM_3D_ROTATION_OFFSET + 12) as u32,
            |value| value.local_rotation().w,
            |value, w| {
                let mut rot = value.local_rotation();
                rot.w = w;
                value.set_local_rotation(rot);
            },
        )
        .unwrap();
        let mut paused = Vec::new();
        for clock in [TweenClock::Manual, TweenClock::GAME, TweenClock::REAL] {
            let entity = world.spawn();
            world.add_component(entity, Transform3D::identity());
            let handle = acacia_tween::engine::clip_play(
                &TweenClip::to(
                    TweenTarget::local_rotation_3d(entity).unwrap(),
                    Quaternion::IDENTITY,
                    10.,
                    TweenSettings {
                        clock,
                        ..Default::default()
                    },
                )
                .unwrap(),
                &mut world,
            )
            .unwrap();
            acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
            paused.push(handle);
            acacia_tween::engine::clip_play(
                &TweenClip::to(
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
                .unwrap(),
                &mut world,
            )
            .unwrap();
        }
        TweenPlugin::advance_manual(&mut world, 1.).unwrap();
        for handle in paused {
            assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
        }
    }
}

#[cfg(feature = "measurement")]
#[test]
fn a_manual_epoch_bounds_global_inspection_independently_of_phase_count() {
    let mut world = World::new();
    for _ in 0..128 {
        acacia_tween::engine::handle_pause(
            &acacia_tween::engine::clip_play(&TweenClip::delay(10.).unwrap(), &mut world).unwrap(),
            &mut world,
        )
        .unwrap();
    }
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    let metrics = measurement::take();
    assert_eq!(metrics.stages[measurement::Stage::Maintenance as usize].calls, 2);
    assert_eq!(metrics.stages[measurement::Stage::Preflight as usize].calls, 1);
    // The second pass has nothing to recheck.
    assert_eq!(metrics.maintenance_roots, 128);
}

fn paused_position(world: &mut World) -> (acacia_core::Entity, TweenHandle) {
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            acacia_core::Vector3::UNIT_X,
            10.,
            Default::default(),
        )
        .unwrap(),
        world,
    )
    .unwrap();
    acacia_tween::engine::handle_pause(&handle, world).unwrap();
    (entity, handle)
}

#[cfg(feature = "measurement")]
#[test]
fn unchanged_structure_skips_target_checks_until_something_moves() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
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
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    let clip = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        acacia_core::Vector3::UNIT_X,
        10.,
        Default::default(),
    )
    .unwrap();
    acacia_tween::engine::handle_pause(&acacia_tween::engine::clip_play(&clip, &mut world).unwrap(), &mut world)
        .unwrap();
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
    world.add_component(entity, Transform3D::identity());
    acacia_tween::engine::handle_pause(
        &acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::local_rotation_3d(entity).unwrap(),
                Quaternion::IDENTITY,
                10.,
                Default::default(),
            )
            .unwrap(),
            world,
        )
        .unwrap(),
        world,
    )
    .unwrap();
    entity
}

#[cfg(feature = "measurement")]
#[test]
fn rotation_targets_skip_checks_while_nothing_writes_a_field() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    paused_rotation(&mut world);
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    assert_eq!(measurement::take().target_checks, 0);
}

#[cfg(feature = "measurement")]
#[test]
fn rotation_targets_are_checked_on_every_pass_while_a_tween_writes_a_field() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = paused_rotation(&mut world);
    let w = acacia_tween::engine::binding_register_native::<_, Transform3D>(
        &mut world,
        "rotation.w",
        (acacia_ecs::engine::TRANSFORM_3D_ROTATION_OFFSET + 12) as u32,
        |value| value.local_rotation().w,
        |value, w| {
            let mut rot = value.local_rotation();
            rot.w = w;
            value.set_local_rotation(rot);
        },
    )
    .unwrap();
    acacia_tween::engine::handle_pause(
        &acacia_tween::engine::clip_play(
            &TweenClip::to(
                TweenTarget::component(entity, w).unwrap(),
                1.,
                10.,
                TweenSettings {
                    conflict: TweenConflictPolicy::Coexist,
                    ..Default::default()
                },
            )
            .unwrap(),
            &mut world,
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    measurement::take();
    TweenPlugin::advance_manual(&mut world, 0.1).unwrap();
    // The field writer itself is numeric, so neither pass checks it.
    assert_eq!(measurement::take().target_checks, 2);
}

#[test]
fn structural_changes_still_reap_paused_targets_in_other_domains() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let (destroyed, destroyed_handle) = paused_position(&mut world);
    let (stripped, stripped_handle) = paused_position(&mut world);
    TweenPlugin::advance_manual(&mut world, 0.).unwrap();
    assert!(
        acacia_tween::engine::handle_is_active(&destroyed_handle, &world)
            && acacia_tween::engine::handle_is_active(&stripped_handle, &world)
    );
    world.despawn(destroyed);
    world.remove_component::<Transform3D>(stripped);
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
    let mut t = world.get_component_mut::<Transform3D>(entity).unwrap();
    let mut pos = t.local_position();
    pos.x = f32::NAN;
    t.set_local_position(pos);
}

#[test]
fn a_running_playback_overwrites_a_bad_value_written_directly() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let (entity, handle) = paused_position(&mut world);
    acacia_tween::engine::handle_resume(&handle, &mut world).unwrap();
    let tick = |world: &mut World| {
        runtime::advance(world, 1., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    };
    tick(&mut world);
    write_nan(&mut world, entity);
    tick(&mut world);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    let position = world.get_component::<Transform3D>(entity).unwrap().local_position();
    assert!((position.x - 0.2).abs() < 1e-5);
}

#[test]
fn a_paused_playback_notices_a_bad_value_only_after_a_structural_change() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let (entity, handle) = paused_position(&mut world);
    let tick = |world: &mut World| {
        runtime::advance(world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    };
    tick(&mut world);
    write_nan(&mut world, entity);
    tick(&mut world);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    world.spawn();
    tick(&mut world);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::BindingInvalidated);
}

#[cfg(feature = "measurement")]
#[test]
fn a_step_skips_target_checks_while_structure_is_unchanged() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    for _ in 0..16 {
        acacia_tween::engine::handle_resume(&paused_position(&mut world).1, &mut world).unwrap();
    }
    let tick = |world: &mut World| {
        runtime::advance(world, 0.1, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    };
    tick(&mut world);
    measurement::take();
    tick(&mut world);
    assert_eq!(measurement::take().target_checks, 0);
}
