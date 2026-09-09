use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use acacia_ecs::{Component, ComponentTypeId, Entity, Schedule, World};

use super::{
    install_coroutine_systems, pump_coroutines, CoroutineFault, CoroutinePhase, CoroutineStatus,
    Coroutines,
};
use crate::{NativeScriptRegistry, TimeResource};

#[path = "ecs_support.rs"]
mod support;
use support::*;

#[path = "ecs_concurrency.rs"]
mod concurrency;

#[path = "ecs_barriers.rs"]
mod barriers;

#[test]
fn declared_coroutines_enforce_access_and_isolate_faults_in_both_entrypoints() {
    for installed in [false, true] {
        let (mut world, registry, [entity, _], [cid, _]) = setup(false);
        world.add_component(entity, Secret(7));
        let handle =
            world
                .get_component::<Coroutines>(entity)
                .unwrap()
                .spawn(cid, |slot| async move {
                    slot.request(|cx| cx.get_mut::<Secret>().unwrap().0 = 99)
                        .await;
                });
        let neighbor =
            world
                .get_component::<Coroutines>(entity)
                .unwrap()
                .spawn(cid, |slot| async move {
                    slot.request(|cx| {
                        assert!(cx.get::<Coroutines>().unwrap().is_empty());
                        cx.get_mut::<Left>().unwrap().value += 1;
                    })
                    .await;
                });
        if installed {
            schedule(registry).run_once(&mut world);
        } else {
            pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
        }
        assert_eq!(
            handle.status(),
            CoroutineStatus::Faulted(CoroutineFault::Panicked)
        );
        assert_eq!(neighbor.status(), CoroutineStatus::Completed);
        assert_eq!(world.get_component::<Secret>(entity).unwrap().0, 7);
        assert_eq!(
            crate::test_support::script::<Left>(&world, entity, cid).value,
            1
        );
    }
}

#[test]
fn declared_structural_commands_commit_before_the_coroutine_continues() {
    let (mut world, registry, [left, right], [lcid, rcid]) = setup(false);
    let target = world.spawn();
    let left_handle =
        world
            .get_component::<Coroutines>(left)
            .unwrap()
            .spawn(lcid, |slot| async move {
                slot.request(move |cx| cx.destroy(target)).await;
                slot.request(move |cx| {
                    assert!(!cx.is_alive(target));
                    cx.get_mut::<Left>().unwrap().value = 2;
                })
                .await;
            });
    world
        .get_component::<Coroutines>(right)
        .unwrap()
        .spawn(rcid, |slot| async move {
            slot.request(move |cx| {
                assert!(
                    cx.is_alive(target),
                    "peer observes the world before the command barrier"
                );
                cx.get_mut::<Right>().unwrap().value = 1;
            })
            .await;
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(left_handle.status(), CoroutineStatus::Completed);
    assert_eq!(
        crate::test_support::script::<Left>(&world, left, lcid).value,
        2
    );
    assert_eq!(
        crate::test_support::script::<Right>(&world, right, rcid).value,
        1
    );
    assert!(!world.is_alive(target));
}

#[test]
fn declared_self_destruction_cancels_before_resumption() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let resumed = Arc::new(AtomicBool::new(false));
    let seen = resumed.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity).destroy(entity).await;
            seen.store(true, Ordering::SeqCst);
        });
    schedule(registry).run_once(&mut world);
    assert!(!world.is_alive(entity));
    assert!(!resumed.load(Ordering::SeqCst));
    assert_eq!(handle.status(), CoroutineStatus::Cancelled);
}

#[test]
fn declared_disable_stops_resumption_until_reenabled() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.request(|cx| cx.set_script_enabled(false)).await;
            slot.request(|cx| cx.get_mut::<Left>().unwrap().value = 1)
                .await;
        });
    let mut schedule = schedule(registry);
    schedule.run_once(&mut world);
    assert_eq!(handle.status(), CoroutineStatus::Running);
    assert_eq!(
        crate::test_support::script::<Left>(&world, entity, cid).value,
        0
    );
    crate::lifecycle::states_mut(&mut world).set_enabled(entity, cid, true);
    schedule.run_once(&mut world);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
    assert_eq!(
        crate::test_support::script::<Left>(&world, entity, cid).value,
        1
    );
}

#[test]
fn panicking_declared_request_rolls_back_commands_and_lifecycle_writes() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let target = world.spawn();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.request(move |cx| {
                cx.destroy(target);
                cx.set_script_enabled(false);
                panic!("abort request");
            })
            .await;
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(
        handle.status(),
        CoroutineStatus::Faulted(CoroutineFault::Panicked)
    );
    assert!(world.is_alive(target));
    assert!(world
        .get_resource::<crate::NativeScriptStates>()
        .unwrap()
        .is_enabled(entity, cid));
}

#[test]
fn a_child_spawned_on_a_worker_waits_for_the_next_admission_boundary() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let parent = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let co = slot.context(entity);
            co.spawn_coroutine(move |child| async move {
                child
                    .with_world(|cx| {
                        assert_eq!(cx.get::<Left>().unwrap().value, 1);
                        cx.get_mut::<Left>().unwrap().value = 2;
                    })
                    .await;
            })
            .await;
            co.with_world(|cx| cx.get_mut::<Left>().unwrap().value = 1)
                .await;
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(parent.status(), CoroutineStatus::Completed);
    assert_eq!(
        crate::test_support::script::<Left>(&world, entity, cid).value,
        2
    );
}
