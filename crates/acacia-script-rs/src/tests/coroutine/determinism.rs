use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

use acacia_core::__private::sync::Mutex;
use acacia_ecs::Component;

use super::test_support::{setup, Owner};
use super::{pump_coroutines, CoroutinePhase, Coroutines};
use crate::TimeResource;

#[test]
fn admission_is_entity_order_then_local_fifo_despite_insertion_and_archetype_order() {
    let (mut world, registry, first, cid) = setup();
    let second = world.spawn();
    world
        .add_boxed_component_by_id(second, cid, Box::new(Owner::default()))
        .unwrap();
    world.register_component::<u32>("marker");
    world.add_component(first, 1_u32);
    let log = Arc::new(Mutex::new(Vec::new()));
    for (entity, label) in [(second, 20), (first, 10), (second, 21), (first, 11)] {
        let log = log.clone();
        world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .spawn(cid, |_| async move {
                log.lock().push(label);
            });
    }
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 4);
    assert_eq!(*log.lock(), vec![10, 11, 20, 21]);
}

#[test]
fn retained_tasks_keep_fifo_ahead_of_new_tasks_across_frames() {
    let (mut world, registry, first, cid) = setup();
    let second = world.spawn();
    world
        .add_boxed_component_by_id(second, cid, Box::new(Owner::default()))
        .unwrap();
    let log = Arc::new(Mutex::new(Vec::new()));
    for (entity, label) in [(first, 1), (second, 2)] {
        let log = log.clone();
        world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .spawn(cid, |slot| async move {
                slot.context(entity).next_frame().await;
                log.lock().push(label);
            });
    }
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    let newest = log.clone();
    world
        .get_component::<Coroutines>(first)
        .unwrap()
        .spawn(cid, |_| async move {
            newest.lock().push(3);
        });
    world
        .get_resource_mut::<TimeResource>()
        .unwrap()
        .frame_count = 1;
    let report = pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(report.completed, 3);
    assert_eq!(*log.lock(), vec![1, 2, 3]);
}

#[derive(Clone, Default)]
struct Earlier;

#[test]
fn script_execution_order_precedes_entity_and_spawn_order() {
    use crate::__private::{deserialize_thunk, make_record, EMPTY_ACCESS, EMPTY_FIELDS};
    let mut earlier = make_record::<Earlier>(
        "coroutines::Earlier",
        deserialize_thunk::<Earlier>,
        [None; 11],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    );
    earlier.execution_order = -10;
    let later = make_record::<Owner>(
        Owner::name(),
        deserialize_thunk::<Owner>,
        [None; 11],
        [EMPTY_ACCESS; 5],
        EMPTY_FIELDS,
    );
    let mut registry = crate::test_support::registry_of(&[later, earlier]);
    let mut world = crate::test_support::world_with_columns(&mut registry);
    let log = Arc::new(Mutex::new(Vec::new()));
    for (name, label) in [(Owner::name(), 2), ("coroutines::Earlier", 1)] {
        let cid = crate::test_support::cid_of(&registry, name);
        let entity = world.spawn();
        let value: Box<dyn core::any::Any + Send + Sync> = if label == 1 {
            Box::new(Earlier)
        } else {
            Box::new(Owner::default())
        };
        world.add_boxed_component_by_id(entity, cid, value).unwrap();
        let log = log.clone();
        world
            .get_component::<Coroutines>(entity)
            .unwrap()
            .spawn(cid, |_| async move {
                log.lock().push(label);
            });
    }
    pump_coroutines(&mut world, &registry, CoroutinePhase::Update);
    assert_eq!(*log.lock(), vec![1, 2]);
}
