use super::*;
use acacia_tween::TweenOutcome;
use acacia_tween_ffi::{acacia_tween_advance, acacia_tween_kill_all_for_entity};

#[test]
fn repeated_kill_delivers_one_terminal_record_and_releases_all_roots() {
    let mut world = make_world(1);
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    enter_world(&mut world, |scope| {
        for observer in 1..=1025 {
            let lease = Lease::play(&position(entity), observer).unwrap();
            assert_eq!(lease.control(2, 0.0), StatusCode::Ok);
            assert_eq!(lease.snapshot().outcome, TweenOutcome::Killed as u8);
            let records = drain();
            assert_eq!(records.len(), 1);
            assert_eq!(records[0].callback_id, observer);
            assert_eq!(records[0].invoke, 4);
            assert_eq!(
                scope.with_mut(|world| world.resource::<TweenRuntime>().active_count()),
                0
            );
        }
    })
    .unwrap();
}

#[test]
fn missing_targets_and_components_retire_active_paused_delayed_and_forced_playback() {
    for remove_component in [false, true] {
        for state in 0..3 {
            for forced in [false, true] {
                let mut world = make_world(1);
                let entity = world.spawn();
                world.add_component(entity, LocalTransform3D::identity());
                enter_world(&mut world, |scope| {
                    let mut wire = position(entity);
                    if state == 2 {
                        wire["nodes"][0]["settings"]["delay"] = 20.into();
                    }
                    let lease = Lease::play(&wire, 7).unwrap();
                    if state == 1 {
                        assert_eq!(lease.control(0, 0.0), StatusCode::Ok);
                    }
                    if remove_component {
                        scope.with_mut(|world| {
                            world.remove_component::<LocalTransform3D>(entity);
                        });
                    } else {
                        scope.with_mut(|world| {
                            world.despawn(entity);
                        });
                    }
                    let status = if forced {
                        lease.control(4, 0.0)
                    } else {
                        acacia_tween_advance(0.0, 2, 0)
                    };
                    assert_eq!(status, StatusCode::Ok);
                    let expected = if remove_component {
                        TweenOutcome::BindingInvalidated
                    } else {
                        TweenOutcome::TargetDestroyed
                    };
                    assert_eq!(lease.snapshot().outcome, expected as u8);
                    let records = drain();
                    assert_eq!(records.len(), 1);
                    assert_eq!(records[0].callback_id, 7);
                    assert_eq!(
                        scope.with_mut(|world| world.resource::<TweenRuntime>().active_count()),
                        0
                    );
                })
                .unwrap();
            }
        }
    }
}

#[test]
fn kill_all_covers_all_matching_properties_without_touching_other_entities() {
    let mut world = make_world(4);
    let a = world.spawn();
    let b = world.spawn();
    world.add_component(a, LocalTransform3D::identity());
    world.add_component(b, LocalTransform3D::identity());
    enter_world(&mut world, |_scope| {
        let first = Lease::play(&position(a), 1).unwrap();
        let mut scale = position(a);
        scale["nodes"][0]["target"]["transform"] = 5.into();
        let second = Lease::play(&scale, 2).unwrap();
        let other = Lease::play(&position(b), 3).unwrap();
        assert_eq!(
            acacia_tween_kill_all_for_entity(ffi_entity(a)),
            StatusCode::Ok
        );
        assert_eq!(first.snapshot().outcome, TweenOutcome::Killed as u8);
        assert_eq!(second.snapshot().outcome, TweenOutcome::Killed as u8);
        assert_eq!(other.snapshot().outcome, 255);
        assert_eq!(drain().len(), 2);
    })
    .unwrap();
}
