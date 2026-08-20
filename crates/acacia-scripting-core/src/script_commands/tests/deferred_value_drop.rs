use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

fn register_drop_tracked_value(
    world: &mut World,
    component_id: ComponentTypeId,
    name: &'static str,
    counter: &'static AtomicUsize,
) {
    let layout = std::alloc::Layout::new::<usize>();
    world.component_registry_mut().register_by_id(
        component_id,
        layout,
        Some(acacia_core::DropFn::new(layout, move |_| {
            counter.fetch_add(1, Ordering::SeqCst);
        })),
        None,
        name,
    );
}

fn deferred_drop_tracked_value(
    component_id: ComponentTypeId,
    trailing_bytes: usize,
) -> DeferredComponentValue {
    let size = std::mem::size_of::<usize>() + trailing_bytes;
    DeferredComponentValue::new(component_id, vec![0u8; size])
}

#[test]
fn flush_insert_component_by_id_drops_value_when_entity_dies() {
    static DROP_COUNT: AtomicUsize = AtomicUsize::new(0);

    let mut world = setup();
    let entity = world.spawn();
    let component_id = ComponentTypeId::next_dynamic();
    register_drop_tracked_value(&mut world, component_id, "DeadInsertDropValue", &DROP_COUNT);
    let value = deferred_drop_tracked_value(component_id, 0);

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
    register_drop_tracked_value(
        &mut world,
        component_id,
        "RejectedInsertDropValue",
        &DROP_COUNT,
    );
    let value = deferred_drop_tracked_value(component_id, 1);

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
    register_drop_tracked_value(
        &mut world,
        component_id,
        "SuccessfulInsertDropValue",
        &DROP_COUNT,
    );
    let value = deferred_drop_tracked_value(component_id, 0);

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
    register_drop_tracked_value(
        &mut world,
        component_id,
        "DeadInstanceDropValue",
        &DROP_COUNT,
    );
    let value = deferred_drop_tracked_value(component_id, 0);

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
    register_drop_tracked_value(
        &mut world,
        component_id,
        "RejectedInstanceDropValue",
        &DROP_COUNT,
    );
    let value = deferred_drop_tracked_value(component_id, 1);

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
    register_drop_tracked_value(
        &mut world,
        component_id,
        "SuccessfulInstanceDropValue",
        &DROP_COUNT,
    );
    let value = deferred_drop_tracked_value(component_id, 0);

    push_command(CoreCommand::AddInstanceById { entity, value });
    flush_core_commands(&mut world);

    assert_eq!(world.get_instance_count_by_id(entity, component_id), 1);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 0);
    drop(world);
    assert_eq!(DROP_COUNT.load(Ordering::SeqCst), 1);
}
