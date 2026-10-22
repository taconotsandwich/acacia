use alloc::{borrow::ToOwned, boxed::Box, string::String, sync::Arc};
use core::sync::atomic::{AtomicUsize, Ordering};

use crate::{World, WorldAccess};
use acacia_core::ComponentTypeId;

#[derive(Clone)]
struct ScriptValue {
    text: String,
    drops: Arc<AtomicUsize>,
}

impl Drop for ScriptValue {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn dynamic_typed_rows_own_clone_and_drop_script_values() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_typed_by_id::<ScriptValue>(id, "ScriptValue");
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(
            entity,
            id,
            Box::new(ScriptValue {
                text: "original".to_owned(),
                drops: drops.clone(),
            }),
        )
        .unwrap();
    assert!(world.get_component_bytes_by_id(entity, id).is_none());
    let cloned = world.clone_single_entity(entity, &[id]);
    {
        let cell = WorldAccess::from_world(&mut world);
        let mut row = cell.component_row_mut_by_id_unasserted(cloned, id).unwrap();
        row.any_mut()
            .unwrap()
            .downcast_mut::<ScriptValue>()
            .unwrap()
            .text
            .push_str(" clone");
    }
    let mut snapshot = world.snapshot();
    {
        let cell = WorldAccess::from_world(&mut snapshot);
        let mut row = cell.component_row_mut_by_id_unasserted(entity, id).unwrap();
        assert_eq!(row.typed_mut::<ScriptValue>().unwrap().text, "original");
        drop(row);
        let mut row = cell.component_row_mut_by_id_unasserted(cloned, id).unwrap();
        assert_eq!(
            row.typed_mut::<ScriptValue>().unwrap().text,
            "original clone"
        );
    }
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert!(world.despawn(entity));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
    drop(world);
    assert_eq!(drops.load(Ordering::SeqCst), 2);
    drop(snapshot);
    assert_eq!(drops.load(Ordering::SeqCst), 4);
}

#[test]
fn wrong_boxed_type_is_rejected_before_changing_the_entity() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_typed_by_id::<String>(id, "ScriptText");
    let entity = world.spawn();
    assert_eq!(
        world.add_boxed_component_by_id(entity, id, Box::new(7_u32)),
        Err("component value type does not match registration")
    );
    assert!(!world.has_component_by_id(entity, id));
    world
        .add_boxed_component_by_id(entity, id, Box::new(String::from("valid")))
        .unwrap();
    assert_eq!(
        world.add_boxed_component_by_id(entity, id, Box::new(7_u32)),
        Err("component value type does not match registration")
    );
    let cell = WorldAccess::from_world(&mut world);
    let mut row = cell.component_row_mut_by_id_unasserted(entity, id).unwrap();
    assert_eq!(row.typed_mut::<String>().unwrap(), "valid");
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn erased_projection_retains_the_exclusive_column_guard() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_typed_by_id::<String>(id, "ScriptText");
    let entity = world.spawn();
    world
        .add_boxed_component_by_id(entity, id, Box::new(String::new()))
        .unwrap();
    let cell = WorldAccess::from_world(&mut world);
    let mut row = cell.component_row_mut_by_id_unasserted(entity, id).unwrap();
    let text = row.any_mut().unwrap().downcast_mut::<String>().unwrap();
    let _overlap = cell.component_row_mut_by_id_unasserted(entity, id);
    text.push_str("unreachable");
}

#[test]
fn erased_projection_does_not_reinterpret_byte_storage() {
    let mut world = World::new();
    let id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        id,
        core::alloc::Layout::new::<u32>(),
        None,
        None,
        "Bytes",
    );
    let entity = world.spawn();
    world
        .add_component_by_id(entity, id, &7_u32.to_ne_bytes())
        .unwrap();
    let cell = WorldAccess::from_world(&mut world);
    let mut row = cell.component_row_mut_by_id_unasserted(entity, id).unwrap();
    assert!(row.any_mut().is_none());
    assert!(row.typed_mut::<u32>().is_none());
}
