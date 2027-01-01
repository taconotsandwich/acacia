use crate::{
    handle::{PlaybackLease, tests::settled},
    *,
};
use acacia_core::Vector3;
use acacia_ecs::{World, transform3d::Transform3D};
use std::{
    future::Future,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
};

struct InterruptOnWake {
    lease: Arc<PlaybackLease>,
    terminal: bool,
}
impl Wake for InterruptOnWake {
    fn wake(self: Arc<Self>) {
        if self.terminal {
            self.lease.terminate(TweenOutcome::SessionReset);
        } else {
            self.lease
                .cancel_requested
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }
}

#[test]
fn a_local_transform_start_rejects_a_value_of_the_wrong_kind() {
    use crate::target::TransformProperty;
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    assert_eq!(
        runtime::play_local_transform(
            &mut world,
            entity,
            TransformProperty::LocalPosition3D,
            acacia_value::ValueShape::Float,
            None,
            acacia_value::Value::from_f32(1.),
            Default::default(),
            1.,
        )
        .err(),
        Some(TweenError::MissingBinding)
    );
}

#[test]
fn a_domain_schedule_lasts_only_until_a_root_changes() {
    const FRAME: f64 = 1. / 60.;
    fn tick(world: &mut World) {
        runtime::advance(world, FRAME, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    }
    fn covered(world: &World) -> bool {
        let runtime = world.get_resource::<runtime::Tween>().unwrap();
        let domain = runtime
            .domain_order
            .domain_if_present(TweenClock::GAME, TweenUpdatePhase::Update)
            .unwrap();
        runtime.schedules[domain].covers(runtime.schedule_epoch, FRAME)
    }
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let clip = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::UNIT_X,
        10.,
        TweenSettings {
            conflict: TweenConflictPolicy::Coexist,
            ..Default::default()
        },
    )
    .unwrap();
    let handle = crate::engine::clip_play(&clip, &mut world).unwrap();
    assert!(!covered(&world));
    tick(&mut world);
    assert!(covered(&world));
    crate::engine::handle_set_time_scale(&handle, &mut world, 2.).unwrap();
    assert!(!covered(&world));
    tick(&mut world);
    assert!(covered(&world));
    let other = crate::engine::clip_play(&clip, &mut world).unwrap();
    assert!(!covered(&world));
    tick(&mut world);
    assert!(covered(&world));
    crate::engine::handle_kill(&other, &mut world).unwrap();
    assert!(!covered(&world));
}

#[test]
fn an_owners_retirement_waker_interrupts_the_remaining_claims() {
    for terminal in [false, true] {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        let target = TweenTarget::local_position_3d(entity).unwrap();
        let clip = TweenClip::to(
            target.clone(),
            Vector3::UNIT_X,
            10.,
            TweenSettings {
                conflict: TweenConflictPolicy::Coexist,
                ..Default::default()
            },
        )
        .unwrap();
        let first = crate::engine::clip_play(&clip, &mut world).unwrap();
        let second = crate::engine::clip_play(&clip, &mut world).unwrap();
        runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        let incoming = crate::engine::clip_play(
            &TweenClip::to(
                target,
                Vector3::UNIT_Y,
                1.,
                TweenSettings {
                    clock: TweenClock::Manual,
                    ..Default::default()
                },
            )
            .unwrap(),
            &mut world,
        )
        .unwrap();
        let waker = Waker::from(Arc::new(InterruptOnWake {
            lease: runtime::observe(&mut world, incoming.id()).unwrap().unwrap(),
            terminal,
        }));
        let mut wait = first.wait_async(&mut world, None).unwrap();
        let mut incoming_wait = incoming.wait_async(&mut world, None).unwrap();
        assert_eq!(
            Pin::new(&mut wait).poll(&mut Context::from_waker(&waker)),
            Poll::Pending
        );
        TweenPlugin::advance_manual(&mut world, 0.).unwrap();
        assert_eq!(settled(&mut wait).outcome, TweenOutcome::Replaced);
        assert!(crate::engine::handle_is_active(&second, &world));
        assert_eq!(
            settled(&mut incoming_wait).outcome,
            if terminal {
                TweenOutcome::SessionReset
            } else {
                TweenOutcome::Canceled
            }
        );
        world.swap_events();
        let events = world.read_events::<TweenTerminated>().unwrap();
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|event| event.tween_id != second.id()));
    }
}

#[test]
fn between_phase_interruptions_precede_claims_and_preserve_existing_owners() {
    for terminal in [false, true] {
        for policy in [TweenConflictPolicy::Replace, TweenConflictPolicy::Reject] {
            let mut world = World::new();
            world.register_component::<Transform3D>("Transform");
            let entity = world.spawn();
            world.add_component(entity, Transform3D::identity());
            let target = TweenTarget::local_position_3d(entity).unwrap();
            let owner = crate::engine::clip_play(
                &TweenClip::to(target.clone(), Vector3::UNIT_X * 10., 10., Default::default()).unwrap(),
                &mut world,
            )
            .unwrap();
            runtime::advance(&mut world, 1., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            let owner_before = owner.get_snapshot(&world).unwrap();
            let incoming = crate::engine::clip_play(
                &TweenClip::to(
                    target,
                    Vector3::UNIT_X * 20.,
                    1.,
                    TweenSettings {
                        clock: TweenClock::Manual,
                        conflict: policy,
                        ..Default::default()
                    },
                )
                .unwrap(),
                &mut world,
            )
            .unwrap();
            let trigger = crate::engine::clip_play(
                &TweenClip::delay(0.)
                    .unwrap()
                    .with(TweenSettings {
                        clock: TweenClock::Manual,
                        update_phase: TweenUpdatePhase::EarlyUpdate,
                        ..Default::default()
                    })
                    .unwrap(),
                &mut world,
            )
            .unwrap();
            let waker = Waker::from(Arc::new(InterruptOnWake {
                lease: runtime::observe(&mut world, incoming.id()).unwrap().unwrap(),
                terminal,
            }));
            let mut wait = trigger.wait_async(&mut world, None).unwrap();
            let mut incoming_wait = incoming.wait_async(&mut world, None).unwrap();
            assert_eq!(
                Pin::new(&mut wait).poll(&mut Context::from_waker(&waker)),
                Poll::Pending
            );
            TweenPlugin::advance_manual(&mut world, 0.).unwrap();
            let outcome = if terminal {
                TweenOutcome::SessionReset
            } else {
                TweenOutcome::Canceled
            };
            assert_eq!(settled(&mut incoming_wait).outcome, outcome);
            assert!(crate::engine::handle_is_active(&owner, &world));
            assert_eq!(owner.get_snapshot(&world).unwrap(), owner_before);
            assert_eq!(
                world.get_component::<Transform3D>(entity).unwrap().local_position(),
                Vector3::UNIT_X
            );
            world.swap_events();
            let events = world.read_events::<TweenTerminated>().unwrap();
            assert_eq!(events.len(), 2);
            assert!(events.iter().all(|event| event.tween_id != owner.id()));
            assert_eq!(
                events
                    .iter()
                    .find(|event| event.tween_id == incoming.id())
                    .unwrap()
                    .outcome,
                outcome
            );
            drop(events);
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
            runtime::advance(&mut world, 1., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert_eq!(
                world.get_component::<Transform3D>(entity).unwrap().local_position(),
                Vector3::UNIT_X * 2.
            );
        }
    }
}
