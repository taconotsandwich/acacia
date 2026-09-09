use super::*;

use std::sync::Mutex;

fn prototype(world: &mut World) -> Entity {
    world.register_clonable_component::<u32>("value");
    let entity = world.spawn();
    world.add_component(entity, 41_u32);
    entity
}

#[test]
fn declared_instantiation_and_destruction_commit_in_request_order() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let prototype = prototype(&mut world);
    let result = Arc::new(Mutex::new(None));
    let saved = result.clone();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            let co = slot.context(entity);
            let clone = co.instantiate(prototype).await.unwrap();
            co.with_world(move |cx| {
                assert!(cx.is_alive(clone));
                assert!(!cx.is_alive(prototype));
                *saved.lock().unwrap() = Some(clone);
            })
            .await;
        });
    world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity).destroy(prototype).await;
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
    let clone = result.lock().unwrap().unwrap();
    assert_eq!(*world.get_component::<u32>(clone).unwrap(), 41);
    assert!(!world.is_alive(prototype));
}

#[test]
fn cancellation_before_the_barrier_suppresses_instantiation() {
    let (mut world, registry, [left, right], [lcid, rcid]) = setup(false);
    let prototype = prototype(&mut world);
    let before = world.all_entities().count();
    let handle = world
        .get_component::<Coroutines>(left)
        .unwrap()
        .spawn(lcid, |slot| async move {
            slot.context(left).instantiate(prototype).await.unwrap();
        });
    let cancel = handle.clone();
    world
        .get_component::<Coroutines>(right)
        .unwrap()
        .spawn(rcid, |slot| async move {
            slot.request(move |_| cancel.cancel()).await;
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(handle.status(), CoroutineStatus::Cancelled);
    assert_eq!(world.all_entities().count(), before);
}

#[test]
fn a_panicking_barrier_operation_releases_its_reservation_and_faults_only_its_task() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let prototype = prototype(&mut world);
    let before = world.all_entities().count();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.exclusive_request(move |cx| {
                cx.instantiate(prototype).unwrap();
                panic!("rollback reserved clone");
            })
            .await;
        });
    let neighbor =
        world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .spawn(cid, |slot| async move {
                slot.request(|cx| cx.get_mut::<Left>().unwrap().value = 9)
                    .await;
            });
    schedule(registry).run_once(&mut world);
    assert_eq!(
        handle.status(),
        CoroutineStatus::Faulted(CoroutineFault::Panicked)
    );
    assert_eq!(neighbor.status(), CoroutineStatus::Completed);
    assert_eq!(world.all_entities().count(), before);
    assert_eq!(
        crate::test_support::script::<Left>(&world, entity, cid).value,
        9
    );
}

#[test]
fn a_missing_prototype_returns_an_error_without_faulting_the_coroutine() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let dead = world.spawn();
    world.despawn(dead);
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            assert!(slot.context(entity).instantiate(dead).await.is_err());
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(handle.status(), CoroutineStatus::Completed);
}

#[test]
fn a_world_closure_cannot_bypass_declared_allocator_access() {
    let (mut world, registry, [entity, _], [cid, _]) = setup(false);
    let prototype = prototype(&mut world);
    let before = world.all_entities().count();
    let handle = world
        .get_component::<Coroutines>(entity)
        .unwrap()
        .spawn(cid, |slot| async move {
            slot.context(entity)
                .with_world(move |cx| cx.instantiate(prototype))
                .await
                .unwrap();
        });
    schedule(registry).run_once(&mut world);
    assert_eq!(
        handle.status(),
        CoroutineStatus::Faulted(CoroutineFault::Panicked)
    );
    assert_eq!(world.all_entities().count(), before);
}

#[test]
fn discarding_a_barrier_request_cancels_its_task_and_contains_capture_drop_panics() {
    struct Capture {
        dropped: Arc<AtomicBool>,
        panic: bool,
    }
    impl Drop for Capture {
        fn drop(&mut self) {
            self.dropped.store(true, Ordering::SeqCst);
            assert!(!self.panic, "capture drop failed");
        }
    }
    for panic in [false, true] {
        let (mut world, registry, [entity, _], [cid, _]) = setup(false);
        let dropped = Arc::new(AtomicBool::new(false));
        let capture = Capture {
            dropped: dropped.clone(),
            panic,
        };
        let handle =
            world
                .get_component::<Coroutines>(entity)
                .unwrap()
                .spawn(cid, |slot| async move {
                    slot.exclusive_request(move |_| {
                        let _ = &capture;
                        panic!("discarded request must not execute");
                    })
                    .await;
                });
        crate::coroutine::batch::prepare(&mut world, &registry, CoroutinePhase::Update);
        let entry = crate::coroutine::system::declared_entries(&registry)[0];
        let mut pending = crate::coroutine::effects::DeferredEffects::default();
        crate::coroutine::system::run_declared(
            acacia_ecs::WorldAccess::from_world(&mut world),
            &registry,
            entry,
            &crate::coroutine::system::node_access(entry),
            &mut pending,
        );
        assert_eq!(handle.status(), CoroutineStatus::Running);
        drop(pending);
        assert!(dropped.load(Ordering::SeqCst));
        assert_eq!(
            handle.status(),
            if panic {
                CoroutineStatus::Faulted(CoroutineFault::Panicked)
            } else {
                CoroutineStatus::Cancelled
            }
        );
        pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    }
}
