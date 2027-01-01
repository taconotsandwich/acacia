use super::outcomes::{reported_outcome, settled};
use acacia_core::Vector3;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenConflictPolicy, TweenOutcome, TweenPlugin, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn setup() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    (world, entity)
}
fn movement(entity: acacia_core::Entity, to: f32, duration: f64) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::UNIT_X * to,
        duration,
        Default::default(),
    )
    .unwrap()
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert!(TweenPlugin::drain_callbacks(world).failures.is_empty());
}
fn x(world: &World, entity: acacia_core::Entity) -> f32 {
    world.get_component::<Transform3D>(entity).unwrap().local_position().x
}

#[test]
fn delayed_claim_preserves_prior_writes_markers_and_the_victims_boundary_time() {
    for small in [false, true] {
        let (mut world, entity) = setup();
        let delayed = acacia_tween::engine::clip_play(
            &movement(entity, 20., 1.)
                .with(TweenSettings {
                    delay: 0.5,
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let marker = calls.clone();
        let prior = acacia_tween::engine::clip_play(
            &movement(entity, 10., 1.)
                .insert(
                    0.4,
                    acacia_tween::engine::clip_callback(move |_| {
                        marker.fetch_add(1, Ordering::Relaxed);
                    }),
                )
                .unwrap(),
            &mut world,
        )
        .unwrap();
        assert!(
            acacia_tween::engine::handle_is_active(&prior, &world)
                && acacia_tween::engine::handle_is_active(&delayed, &world)
        );
        let mut wait = acacia_tween::engine::handle_wait_async(&prior, &mut world, None).unwrap();
        if small {
            for _ in 0..3 {
                tick(&mut world, 0.25);
            }
        } else {
            tick(&mut world, 0.75);
        }
        assert!((x(&world, entity) - 8.75).abs() < 1e-5);
        let result = settled(&mut wait);
        assert_eq!(result.outcome, TweenOutcome::Replaced);
        assert!((result.elapsed - 0.5).abs() < 1e-12);
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}

#[test]
fn natural_completion_at_activation_boundary_keeps_its_completed_outcome() {
    for pending_first in [false, true] {
        let (mut world, entity) = setup();
        let pending = movement(entity, 20., 1.)
            .with(TweenSettings {
                delay: 0.5,
                ..Default::default()
            })
            .unwrap();
        let (old, new) = if pending_first {
            let new = acacia_tween::engine::clip_play(&pending, &mut world).unwrap();
            (
                acacia_tween::engine::clip_play(&movement(entity, 5., 0.5), &mut world).unwrap(),
                new,
            )
        } else {
            let old = acacia_tween::engine::clip_play(&movement(entity, 5., 0.5), &mut world).unwrap();
            (old, acacia_tween::engine::clip_play(&pending, &mut world).unwrap())
        };
        tick(&mut world, 0.75);
        assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Completed);
        assert!(acacia_tween::engine::handle_is_active(&new, &world));
        assert!((x(&world, entity) - 8.75).abs() < 1e-5);
    }
}

#[test]
fn rejected_deferred_claim_has_an_outcome_and_does_not_replace_the_owner() {
    let (mut world, entity) = setup();
    let reject = acacia_tween::engine::clip_play(
        &movement(entity, 20., 1.)
            .with(TweenSettings {
                delay: 0.5,
                conflict: TweenConflictPolicy::Reject,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let owner = acacia_tween::engine::clip_play(&movement(entity, 10., 2.), &mut world).unwrap();
    tick(&mut world, 0.25);
    assert!(
        acacia_tween::engine::handle_is_active(&reject, &world)
            && acacia_tween::engine::handle_is_active(&owner, &world)
    );
    tick(&mut world, 0.5);
    assert_eq!(reported_outcome(&mut world, &reject), TweenOutcome::ConflictRejected);
    assert!(acacia_tween::engine::handle_is_active(&owner, &world));
    assert!((x(&world, entity) - 3.75).abs() < 1e-5);
}

#[test]
fn rejection_preserves_all_coexisting_owners_and_their_ordered_writes() {
    let (mut world, entity) = setup();
    let settings = TweenSettings {
        conflict: TweenConflictPolicy::Coexist,
        ..Default::default()
    };
    let first = acacia_tween::engine::clip_play(&movement(entity, 10., 2.).with(settings.clone()).unwrap(), &mut world)
        .unwrap();
    let second =
        acacia_tween::engine::clip_play(&movement(entity, 20., 2.).with(settings).unwrap(), &mut world).unwrap();
    tick(&mut world, 0.25);
    let rejected = acacia_tween::engine::clip_play(
        &movement(entity, 30., 1.)
            .with(TweenSettings {
                conflict: TweenConflictPolicy::Reject,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.25);
    assert!(
        acacia_tween::engine::handle_is_active(&first, &world)
            && acacia_tween::engine::handle_is_active(&second, &world)
    );
    assert_eq!(x(&world, entity), 5.);
    assert_eq!(reported_outcome(&mut world, &rejected), TweenOutcome::ConflictRejected);
}

#[test]
fn seek_claims_only_reached_fields_and_captures_their_actual_start() {
    let (mut world, entity) = setup();
    let next = acacia_tween::engine::clip_play(
        &movement(entity, 10., 1.)
            .with(TweenSettings {
                delay: 1.,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let prior = acacia_tween::engine::clip_play(&movement(entity, 10., 1.), &mut world).unwrap();
    tick(&mut world, 0.25);
    acacia_tween::engine::handle_seek(&next, &mut world, 0.).unwrap();
    assert_eq!(x(&world, entity), 2.5);
    assert!(acacia_tween::engine::handle_is_active(&prior, &world));
    acacia_tween::engine::handle_seek(&next, &mut world, 1.5).unwrap();
    assert_eq!(reported_outcome(&mut world, &prior), TweenOutcome::Replaced);
    assert_eq!(x(&world, entity), 6.25);
    acacia_tween::engine::handle_seek(&next, &mut world, 0.).unwrap();
    assert_eq!(x(&world, entity), 2.5);
}

#[test]
fn a_final_zero_duration_child_claims_and_writes_before_the_root_completes() {
    let (mut world, entity) = setup();
    let old = acacia_tween::engine::clip_play(
        &movement(entity, 5., 0.5).append(movement(entity, 10., 0.)).unwrap(),
        &mut world,
    )
    .unwrap();
    let next = acacia_tween::engine::clip_play(
        &movement(entity, 20., 1.)
            .with(TweenSettings {
                delay: 0.5,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    tick(&mut world, 0.75);
    assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Completed);
    assert!(acacia_tween::engine::handle_is_active(&next, &world));
    assert!((x(&world, entity) - 12.5).abs() < 1e-5);
}

#[test]
fn conflict_results_follow_creation_order_after_physical_slots_are_recycled() {
    for recycle in [false, true] {
        for policy in [TweenConflictPolicy::Replace, TweenConflictPolicy::Coexist] {
            let (mut world, entity) = setup();
            let spare = if recycle {
                Some(acacia_tween::engine::clip_play(&TweenClip::delay(10.).unwrap(), &mut world).unwrap())
            } else {
                None
            };
            let old = acacia_tween::engine::clip_play(&movement(entity, 10., 2.), &mut world).unwrap();
            tick(&mut world, 0.25);
            if let Some(spare) = spare {
                acacia_tween::engine::handle_kill(&spare, &mut world).unwrap();
            }
            let new = acacia_tween::engine::clip_play(
                &TweenClip::from_to(
                    TweenTarget::local_position_3d(entity).unwrap(),
                    Vector3::ZERO,
                    Vector3::UNIT_X * 20.,
                    1.,
                    TweenSettings {
                        conflict: policy,
                        ..Default::default()
                    },
                )
                .unwrap(),
                &mut world,
            )
            .unwrap();
            tick(&mut world, 0.25);
            assert_eq!(x(&world, entity), 5.);
            assert!(acacia_tween::engine::handle_is_active(&new, &world));
            assert_eq!(
                acacia_tween::engine::handle_is_active(&old, &world),
                policy == TweenConflictPolicy::Coexist
            );
        }
    }
}

#[test]
fn admission_at_full_capacity_does_not_prematurely_replace_an_owner() {
    let (mut world, entity) = setup();
    TweenPlugin::initialize(&mut world, 1).unwrap();
    let old = acacia_tween::engine::clip_play(&movement(entity, 10., 1.), &mut world).unwrap();
    assert_eq!(
        acacia_tween::engine::clip_play(
            &movement(entity, 20., 1.)
                .with(TweenSettings {
                    delay: 0.5,
                    ..Default::default()
                })
                .unwrap(),
            &mut world
        )
        .unwrap_err(),
        acacia_tween::TweenError::CapacityExceeded
    );
    assert!(acacia_tween::engine::handle_is_active(&old, &world));
    tick(&mut world, 0.5);
    assert_eq!(x(&world, entity), 5.);
}

#[test]
fn explicit_starts_wait_for_activation_and_seek_restores_nonuniform_scale() {
    let (mut world, entity) = setup();
    world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_scale(Vector3::new(2., 3., 4.));
    let scale = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::uniform_scale_3d(entity).unwrap(),
            10.,
            1.,
            TweenSettings {
                delay: 1.,
                ..Default::default()
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_seek(&scale, &mut world, 1.5).unwrap();
    acacia_tween::engine::handle_seek(&scale, &mut world, 0.).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_scale(),
        Vector3::new(2., 3., 4.)
    );
    let explicit = acacia_tween::engine::clip_play(
        &TweenClip::from_to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::UNIT_X * 50.,
            Vector3::UNIT_X * 100.,
            1.,
            TweenSettings {
                delay: 0.5,
                ..Default::default()
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::clip_play(&movement(entity, 10., 1.), &mut world).unwrap();
    tick(&mut world, 0.25);
    assert_eq!(x(&world, entity), 2.5);
    tick(&mut world, 0.5);
    assert_eq!(x(&world, entity), 62.5);
    acacia_tween::engine::handle_seek(&explicit, &mut world, 0.).unwrap();
    assert_eq!(x(&world, entity), 5.);
}

#[test]
fn final_world_values_follow_parent_changes_at_the_same_boundary() {
    use acacia_ecs::hierarchy::Parent;
    let (mut world, parent) = setup();
    world.register_component::<Parent>("Parent");
    let child = world.spawn();
    world.add_component(child, Transform3D::default());
    world.add_component(child, Parent(parent));
    let clip = TweenClip::to(
        TweenTarget::world_position_3d(child).unwrap(),
        Vector3::UNIT_X * 10.,
        1.,
        Default::default(),
    )
    .unwrap()
    .append(movement(parent, 100., 0.))
    .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    tick(&mut world, 1.);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
    assert_eq!(x(&world, parent), 100.);
    assert_eq!(x(&world, child), -90.);
}

#[cfg(feature = "measurement")]
#[test]
fn crowded_claims_bound_candidate_work_without_conflicting_adjacent_axes() {
    use acacia_tween::{TweenAxis, measurement};
    for count in [32, 256] {
        for (policy, adjacent) in [
            (TweenConflictPolicy::Replace, false),
            (TweenConflictPolicy::Reject, false),
            (TweenConflictPolicy::Coexist, false),
            (TweenConflictPolicy::Reject, true),
        ] {
            let (mut world, entity) = setup();
            let target = TweenTarget::local_position_3d(entity).unwrap();
            let mut owners = Vec::new();
            for _ in 0..count {
                let settings = TweenSettings {
                    conflict: TweenConflictPolicy::Coexist,
                    ..Default::default()
                };
                let clip = if adjacent {
                    TweenClip::to(
                        TweenTarget::axis(target.clone(), TweenAxis::X).unwrap(),
                        10.,
                        100.,
                        settings,
                    )
                    .unwrap()
                } else {
                    movement(entity, 10., 100.).with(settings).unwrap()
                };
                owners.push(acacia_tween::engine::clip_play(&clip, &mut world).unwrap());
            }
            tick(&mut world, 0.);
            let settings = TweenSettings {
                conflict: policy,
                ..Default::default()
            };
            let clip = if adjacent {
                TweenClip::to(TweenTarget::axis(target, TweenAxis::Y).unwrap(), 20., 100., settings).unwrap()
            } else {
                movement(entity, 20., 100.).with(settings).unwrap()
            };
            let incoming = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
            measurement::take();
            tick(&mut world, 0.);
            let metrics = measurement::take();
            if adjacent || policy == TweenConflictPolicy::Coexist {
                assert_eq!(metrics.candidates, 0);
            } else if policy == TweenConflictPolicy::Reject {
                assert_eq!(metrics.overlap_checks, 1);
            } else {
                assert_eq!(metrics.overlap_checks, count);
                assert!(metrics.candidates <= 3 * count);
            }
            assert_eq!(
                acacia_tween::engine::handle_is_active(&incoming, &world),
                adjacent || policy != TweenConflictPolicy::Reject
            );
            for owner in owners {
                assert_eq!(
                    acacia_tween::engine::handle_is_active(&owner, &world),
                    adjacent || policy != TweenConflictPolicy::Replace
                );
            }
        }
    }
}
