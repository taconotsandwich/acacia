use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

struct DropTrackedValue {
    counter: &'static AtomicUsize,
}

impl Drop for DropTrackedValue {
    fn drop(&mut self) {
        self.counter.fetch_add(1, Ordering::SeqCst);
    }
}

unsafe fn drop_tracked_value(value: *mut u8) {
    // SAFETY: every registration of this function below uses the exact layout
    // of `DropTrackedValue`, so `value` addresses one initialized instance.
    unsafe { std::ptr::drop_in_place(value.cast::<DropTrackedValue>()) };
}

fn register_drop_tracked_value(
    world: &mut World,
    component_id: ComponentTypeId,
    name: &'static str,
) {
    // SAFETY: `DropTrackedValue` is Send + Sync + 'static, this is its exact
    // layout, and `drop_tracked_value` drops exactly one instance in place.
    unsafe {
        world.component_registry_mut().register_by_id(
            component_id,
            std::alloc::Layout::new::<DropTrackedValue>(),
            Some(drop_tracked_value),
            None,
            name,
        );
    }
}

unsafe fn deferred_drop_tracked_value(
    component_id: ComponentTypeId,
    counter: &'static AtomicUsize,
    trailing_bytes: usize,
) -> DeferredComponentValue {
    let value = ManuallyDrop::new(DropTrackedValue { counter });
    // SAFETY: the caller guarantees `component_id` is registered with the exact
    // `DropTrackedValue` layout. `value` is live for this copy, and
    // `ManuallyDrop` relinquishes the source ownership after it is copied.
    let mut data = unsafe {
        std::slice::from_raw_parts(
            (&*value as *const DropTrackedValue).cast::<u8>(),
            std::mem::size_of::<DropTrackedValue>(),
        )
    }
    .to_vec();
    data.resize(data.len() + trailing_bytes, 0);
    // SAFETY: by the caller's registration guarantee, `data` starts with one
    // complete, valid, independently owned `DropTrackedValue` representation.
    unsafe { DeferredComponentValue::new(component_id, data) }
}

#[test]
fn flush_insert_component_by_id_drops_value_when_entity_dies() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "DeadInsertDropValue");
    // SAFETY: `component_id` was registered immediately above with the exact
    // `DropTrackedValue` representation and its drop function.
    let value = unsafe { deferred_drop_tracked_value(component_id, &DROP_COUNT, 0) };

    push_command(CoreCommand::Despawn(entity));
    push_command(CoreCommand::InsertComponentById { entity, value });
    flush_core_commands(&mut world);

    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
}

#[test]
fn flush_insert_component_by_id_does_not_drop_size_mismatched_value() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "RejectedInsertDropValue");
    // SAFETY: `component_id` was registered immediately above with the exact
    // `DropTrackedValue` representation and its drop function. A buffer that is
    // not the registered size is not a value of that type, so nothing can be
    // dropped soundly and the value is deliberately left alone.
    let value = unsafe { deferred_drop_tracked_value(component_id, &DROP_COUNT, 1) };

    push_command(CoreCommand::InsertComponentById { entity, value });
    flush_core_commands(&mut world);

    assert!(!world.has_component_by_id(entity, component_id));
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
}

#[test]
fn flush_insert_component_by_id_transfers_value_without_dropping_it() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "SuccessfulInsertDropValue");
    // SAFETY: `component_id` was registered immediately above with the exact
    // `DropTrackedValue` representation and its drop function.
    let value = unsafe { deferred_drop_tracked_value(component_id, &DROP_COUNT, 0) };

    push_command(CoreCommand::InsertComponentById { entity, value });
    flush_core_commands(&mut world);

    assert!(world.has_component_by_id(entity, component_id));
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
}

#[test]
fn flush_add_instance_by_id_drops_value_when_entity_dies() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "DeadInstanceDropValue");
    // SAFETY: `component_id` was registered immediately above with the exact
    // `DropTrackedValue` representation and its drop function.
    let value = unsafe { deferred_drop_tracked_value(component_id, &DROP_COUNT, 0) };

    push_command(CoreCommand::Despawn(entity));
    push_command(CoreCommand::AddInstanceById { entity, value });
    flush_core_commands(&mut world);

    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
}

#[test]
fn flush_add_instance_by_id_does_not_drop_size_mismatched_value() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "RejectedInstanceDropValue");
    // SAFETY: `component_id` was registered immediately above with the exact
    // `DropTrackedValue` representation and its drop function. A buffer that is
    // not the registered size is not a value of that type, so nothing can be
    // dropped soundly and the value is deliberately left alone.
    let value = unsafe { deferred_drop_tracked_value(component_id, &DROP_COUNT, 1) };

    push_command(CoreCommand::AddInstanceById { entity, value });
    flush_core_commands(&mut world);

    assert_eq!(world.get_instance_count_by_id(entity, component_id), 0);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
}

#[test]
fn flush_add_instance_by_id_transfers_value_without_dropping_it() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "SuccessfulInstanceDropValue");
    // SAFETY: `component_id` was registered immediately above with the exact
    // `DropTrackedValue` representation and its drop function.
    let value = unsafe { deferred_drop_tracked_value(component_id, &DROP_COUNT, 0) };

    push_command(CoreCommand::AddInstanceById { entity, value });
    flush_core_commands(&mut world);

    assert_eq!(world.get_instance_count_by_id(entity, component_id), 1);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
}
