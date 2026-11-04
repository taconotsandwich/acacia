use crate::{
    handle::{PlaybackLease, tests::settled},
    *,
};
use acacia_ecs::{World, transform3d::LocalTransform3D};
use glam::Vec3;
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
fn an_owners_retirement_waker_interrupts_the_remaining_claims() {
    for terminal in [false, true] {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        let target = TweenTarget::local_position_3d(entity).unwrap();
        let clip = TweenClip::to(
            target.clone(),
            Vec3::X,
            10.,
            TweenSettings {
                conflict: TweenConflictPolicy::Coexist,
                ..Default::default()
            },
        )
        .unwrap();
        let first = clip.play(&mut world).unwrap();
        let second = clip.play(&mut world).unwrap();
        runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
        let incoming = TweenClip::to(
            target,
            Vec3::Y,
            1.,
            TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            },
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        let waker = Waker::from(Arc::new(InterruptOnWake {
            lease: runtime::observe(&mut world, incoming.id())
                .unwrap()
                .unwrap(),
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
        assert!(second.is_active(&world));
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
            world.register_component::<LocalTransform3D>("Transform");
            let entity = world.spawn();
            world.add_component(entity, LocalTransform3D::identity());
            let target = TweenTarget::local_position_3d(entity).unwrap();
            let owner = TweenClip::to(target.clone(), Vec3::X * 10., 10., Default::default())
                .unwrap()
                .play(&mut world)
                .unwrap();
            runtime::advance(&mut world, 1., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
            let owner_before = owner.get_snapshot(&world).unwrap();
            let incoming = TweenClip::to(
                target,
                Vec3::X * 20.,
                1.,
                TweenSettings {
                    clock: TweenClock::Manual,
                    conflict: policy,
                    ..Default::default()
                },
            )
            .unwrap()
            .play(&mut world)
            .unwrap();
            let trigger = TweenClip::delay(0.)
                .unwrap()
                .with(TweenSettings {
                    clock: TweenClock::Manual,
                    update_phase: TweenUpdatePhase::EarlyUpdate,
                    ..Default::default()
                })
                .unwrap()
                .play(&mut world)
                .unwrap();
            let waker = Waker::from(Arc::new(InterruptOnWake {
                lease: runtime::observe(&mut world, incoming.id())
                    .unwrap()
                    .unwrap(),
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
            assert!(owner.is_active(&world));
            assert_eq!(owner.get_snapshot(&world).unwrap(), owner_before);
            assert_eq!(
                world
                    .get_component::<LocalTransform3D>(entity)
                    .unwrap()
                    .position,
                Vec3::X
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
            runtime::advance(&mut world, 1., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
            assert_eq!(
                world
                    .get_component::<LocalTransform3D>(entity)
                    .unwrap()
                    .position,
                Vec3::X * 2.
            );
        }
    }
}
