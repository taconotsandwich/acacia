use super::*;
use alloc::sync::Arc;

use acacia_ecs::{Phase, Schedule};
use acacia_scripting_core::schedule_sets::NATIVE_SCRIPTS_UPDATE_SET;

use crate::coroutine::test_support::{setup, value, Owner};
use crate::coroutine::{install_coroutine_systems, CoroutineStatus};

#[test]
fn three_world_operations_finish_in_one_pump_with_no_borrow_held_between_them() {
    let (mut world, registry, entity, cid) = setup();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            for _ in 0..3 {
                slot.request(|context| {
                    assert!(context.get::<Coroutines>().unwrap().is_empty());
                    context.get_mut::<Owner>().unwrap().value += 1;
                })
                .await;
            }
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(value(&world, entity, cid), 3);
    assert_eq!((report.requests, report.polls, report.completed), (3, 4, 1));
    assert!(report.failures.is_empty());
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn an_owner_without_tick_callbacks_can_run_its_coroutine() {
    let (mut world, registry, entity, cid) = setup();
    crate::lifecycle::states_mut(&mut world).seed_attached(entity, cid, true);
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |_| async {});
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 1);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn structural_commands_flush_before_the_next_world_request() {
    let (mut world, registry, entity, cid) = setup();
    let prototype = world.spawn();
    world.register_clonable_component::<u32>("value");
    world.add_component(prototype, 41_u32);
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let cloned = slot
                .request(move |context| context.instantiate(prototype).unwrap())
                .await;
            slot.request(move |context| {
                assert!(context.is_alive(cloned));
                context.destroy(cloned);
            })
            .await;
            slot.request(move |context| assert!(!context.is_alive(cloned)))
                .await;
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 1);
    assert_eq!(report.requests, 3);
    assert!(report.failures.is_empty());
}

#[test]
fn pump_installation_is_idempotent_and_orders_after_later_installed_callbacks() {
    let (mut world, registry, entity, cid) = setup();
    let registry = Arc::new(registry);
    let mut schedule = Schedule::new();
    install_coroutine_systems(&mut schedule, registry.clone());
    install_coroutine_systems(&mut schedule, registry);
    schedule.upsert_exclusive_system(
        Phase::Update,
        crate::native_script_update_key(),
        NATIVE_SCRIPTS_UPDATE_SET,
        move |world| {
            world
                .get_component::<Coroutines>(entity)
                .unwrap()
                .spawn(cid, |slot| async move {
                    slot.request(|context| context.get_mut::<Owner>().unwrap().value += 1)
                        .await;
                });
        },
    );
    schedule.run_once(&mut world);
    assert_eq!(value(&world, entity, cid), 1);
}

#[test]
fn request_loop_exhausts_its_budget_and_the_next_task_still_runs() {
    let (mut world, registry, entity, cid) = setup();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            loop {
                slot.request(|_| ()).await;
            }
        });
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.request(|context| context.get_mut::<Owner>().unwrap().value = 9)
                .await;
        });
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].script, "coroutines::Owner");
    assert_eq!(
        handle.status(),
        CoroutineStatus::Faulted(CoroutineFault::PollBudgetExceeded)
    );
    assert_eq!(value(&world, entity, cid), 9);
    assert_eq!(report.completed, 1);
}
