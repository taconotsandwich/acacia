use super::*;

#[test]
fn deferred_component_hooks_observe_final_storage() {
    use std::sync::Mutex;

    let mut world = world_with_components();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let hook_observed = Arc::clone(&observed);
    world.on_add(
        ComponentTypeId::of::<Position>(),
        ComponentHook {
            label: "deferred_add",
            callback: Arc::new(move |world, entity| {
                hook_observed.lock().unwrap().push(
                    world
                        .get_component::<Health>(entity)
                        .map(|health| health.hp),
                );
            }),
        },
    );
    let entity = world.spawn();

    world.defer_component_hooks(|world| {
        world.add_component(
            entity,
            Position {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            },
        );
        assert!(observed.lock().unwrap().is_empty());
        world.add_component(entity, Health { hp: 77 });
    });

    assert_eq!(*observed.lock().unwrap(), vec![Some(77)]);
}

#[test]
fn deferred_component_hooks_preserve_live_storage_despawn_observers() {
    use std::sync::Mutex;

    let mut world = world_with_components();
    let entity = world.spawn();
    world.add_component(entity, Health { hp: 77 });
    let events = Arc::new(Mutex::new(Vec::new()));
    let observer_events = Arc::clone(&events);
    world.register_despawn_observer(move |world, observed| {
        observer_events.lock().unwrap().push((
            "observer",
            world.is_alive(observed),
            world
                .get_component::<Health>(observed)
                .map(|health| health.hp),
        ));
    });
    let hook_events = Arc::clone(&events);
    world.on_remove(
        ComponentTypeId::of::<Health>(),
        ComponentHook {
            label: "deferred_remove",
            callback: Arc::new(move |world, observed| {
                hook_events.lock().unwrap().push((
                    "remove",
                    world.is_alive(observed),
                    world
                        .get_component::<Health>(observed)
                        .map(|health| health.hp),
                ));
            }),
        },
    );

    world.defer_component_hooks(|world| {
        assert!(world.despawn(entity));
        assert_eq!(
            events.lock().unwrap().as_slice(),
            &[("observer", true, Some(77))]
        );
    });

    assert_eq!(
        events.lock().unwrap().as_slice(),
        &[("observer", true, Some(77)), ("remove", false, None)]
    );
}

#[test]
fn panicking_deferred_component_hook_scope_resets_deferral_state() {
    use core::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let calls = Arc::new(AtomicU32::new(0));
    let hook_calls = Arc::clone(&calls);
    world.on_add(
        ComponentTypeId::of::<Position>(),
        ComponentHook {
            label: "panic_recovery",
            callback: Arc::new(move |_world, _entity| {
                hook_calls.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );
    let entity = world.spawn();

    let result = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        world.defer_component_hooks(|world| {
            world.add_component(
                entity,
                Position {
                    x: 1.0,
                    y: 2.0,
                    z: 3.0,
                },
            );
            panic!("stop deferred transaction");
        });
    }));
    assert!(result.is_err());
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    assert!(world.remove_component::<Position>(entity));
    world.add_component(
        entity,
        Position {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_nested_transaction_discards_only_its_own_component_hooks() {
    use std::sync::Mutex;
    let mut world = world_with_components();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let hook_observed = Arc::clone(&observed);
    world.on_add(
        ComponentTypeId::of::<Health>(),
        ComponentHook {
            label: "transaction",
            callback: Arc::new(move |world, entity| {
                hook_observed
                    .lock()
                    .unwrap()
                    .push(world.get_component::<Health>(entity).unwrap().hp);
            }),
        },
    );
    world.defer_component_hooks(|world| {
        let first = world.spawn();
        world.add_component(first, Health { hp: 1 });
        let failed: Result<(), ()> = world.try_defer_component_hooks(|world| {
            let unpublished = world.spawn();
            world.add_component(unpublished, Health { hp: 99 });
            world.despawn(unpublished);
            Err(())
        });
        assert!(failed.is_err());
        let last = world.spawn();
        world.add_component(last, Health { hp: 2 });
        assert!(observed.lock().unwrap().is_empty());
    });
    assert_eq!(*observed.lock().unwrap(), vec![1, 2]);
}
