use alloc::boxed::Box;
use alloc::sync::Arc;
use core::future::{poll_fn, Future};
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use acacia_ecs::World;

use crate::coroutine::test_support::{setup, value, Owner};
use crate::coroutine::{pump_coroutines, CoroutinePhase, CoroutineStatus, Coroutines};
use crate::{NativeScriptRegistry, TimeResource};

fn tick(world: &mut World, registry: &NativeScriptRegistry, phase: CoroutinePhase, frame: u64) {
    world
        .get_resource_mut::<TimeResource>()
        .unwrap()
        .frame_count = frame;
    let report = pump_coroutines(world, registry, phase);
    assert!(report.failures.is_empty(), "{report:?}");
}

#[test]
fn seconds_count_only_active_update_deltas_after_the_initial_frame() {
    let (mut world, registry, entity, cid) = setup();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity).seconds(2.0).await;
            slot.request(|context| context.get_mut::<Owner>().unwrap().value = 42)
                .await;
        });
    tick(&mut world, &registry, CoroutinePhase::Update, 0);
    for frame in 1..=2 {
        tick(&mut world, &registry, CoroutinePhase::Update, frame);
        tick(&mut world, &registry, CoroutinePhase::FixedUpdate, frame);
        tick(&mut world, &registry, CoroutinePhase::EndOfFrame, frame);
    }
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, false);
    for frame in 3..100 {
        tick(&mut world, &registry, CoroutinePhase::Update, frame);
    }
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, true);
    for frame in 100..105 {
        tick(&mut world, &registry, CoroutinePhase::Update, frame);
        assert_eq!(handle.status(), CoroutineStatus::Running);
        assert_eq!(value(&world, entity, cid), 0);
    }
    tick(&mut world, &registry, CoroutinePhase::Update, 105);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
    assert_eq!(value(&world, entity, cid), 42);
}

#[test]
fn fixed_and_end_of_frame_waits_cross_their_own_phase_boundaries() {
    let (mut world, registry, entity, cid) = setup();
    let stage = Arc::new(AtomicUsize::new(0));
    let observed = stage.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let context = slot.context(entity);
            context.next_fixed_update().await;
            observed.store(1, Ordering::SeqCst);
            context.next_fixed_update().await;
            observed.store(2, Ordering::SeqCst);
            context.end_of_frame().await;
            observed.store(3, Ordering::SeqCst);
            context.end_of_frame().await;
            observed.store(4, Ordering::SeqCst);
            context.next_frame().await;
        });
    for (phase, frame, expected) in [
        (CoroutinePhase::Update, 0, 0),
        (CoroutinePhase::FixedUpdate, 0, 1),
        (CoroutinePhase::FixedUpdate, 0, 2),
        (CoroutinePhase::EndOfFrame, 0, 3),
        (CoroutinePhase::Update, 1, 3),
        (CoroutinePhase::EndOfFrame, 1, 4),
        (CoroutinePhase::Update, 1, 4),
    ] {
        tick(&mut world, &registry, phase, frame);
        assert_eq!(stage.load(Ordering::SeqCst), expected);
        assert_eq!(handle.status(), CoroutineStatus::Running);
    }
    tick(&mut world, &registry, CoroutinePhase::Update, 2);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn next_frame_from_fixed_update_skips_the_same_frames_update() {
    let (mut world, registry, entity, cid) = setup();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity).next_frame().await;
        });
    tick(&mut world, &registry, CoroutinePhase::FixedUpdate, 7);
    tick(&mut world, &registry, CoroutinePhase::Update, 7);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    tick(&mut world, &registry, CoroutinePhase::Update, 8);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn predicates_evaluate_once_per_update_frame_and_return_scoped_world_results() {
    let (mut world, registry, entity, cid) = setup();
    let gate = Arc::new(AtomicBool::new(false));
    let checks = Arc::new(AtomicUsize::new(0));
    let seen_gate = gate.clone();
    let seen_checks = checks.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let context = slot.context(entity);
            let until_gate = seen_gate.clone();
            context
                .until(move |world| {
                    assert_eq!(world.entity(), entity);
                    seen_checks.fetch_add(1, Ordering::SeqCst);
                    until_gate.load(Ordering::SeqCst)
                })
                .await;
            context
                .while_(move |_| seen_gate.load(Ordering::SeqCst))
                .await;
        });
    for phase in [
        CoroutinePhase::Update,
        CoroutinePhase::Update,
        CoroutinePhase::FixedUpdate,
        CoroutinePhase::EndOfFrame,
    ] {
        tick(&mut world, &registry, phase, 0);
    }
    assert_eq!(checks.load(Ordering::SeqCst), 1);
    gate.store(true, Ordering::SeqCst);
    tick(&mut world, &registry, CoroutinePhase::Update, 1);
    assert_eq!(checks.load(Ordering::SeqCst), 2);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    gate.store(false, Ordering::SeqCst);
    tick(&mut world, &registry, CoroutinePhase::Update, 1);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    tick(&mut world, &registry, CoroutinePhase::Update, 2);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn a_parked_wait_does_not_block_a_concurrent_world_request() {
    let (mut world, registry, entity, cid) = setup();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let mut wait = Box::pin(slot.context(entity).next_frame());
            poll_fn(|context| {
                assert!(wait.as_mut().poll(context).is_pending());
                core::task::Poll::Ready(())
            })
            .await;
            slot.request(|context| context.get_mut::<Owner>().unwrap().value = 7)
                .await;
            wait.await;
        });
    tick(&mut world, &registry, CoroutinePhase::Update, 0);
    assert_eq!(value(&world, entity, cid), 7);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    tick(&mut world, &registry, CoroutinePhase::Update, 1);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn zero_seconds_still_yields_until_the_next_frame() {
    let (mut world, registry, entity, cid) = setup();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity).seconds(0.0).await;
        });
    tick(&mut world, &registry, CoroutinePhase::Update, 0);
    tick(&mut world, &registry, CoroutinePhase::EndOfFrame, 0);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    tick(&mut world, &registry, CoroutinePhase::Update, 1);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}
