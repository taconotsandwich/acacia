use core::alloc::Layout;

use acacia_core::{CloneFn, DropFn};

use super::*;
use crate::query::policy::{Active, IncludeInactive};

fn register_dynamic_u32(world: &mut World, name: &'static str) -> ComponentTypeId {
    let id = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(id, Layout::new::<u32>(), None, None, name);
    id
}

fn read_dynamic_u32(world: &World, entity: Entity, id: ComponentTypeId) -> u32 {
    let bytes = world.get_component_bytes_by_id(entity, id).expect("dynamic component");
    u32::from_ne_bytes(bytes[..4].try_into().expect("u32 row"))
}

#[test]
fn test_add_component_by_id_success() {
    let mut world = World::new();
    let e = world.spawn();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let result = world.add_component_by_id(e, type_id, &42u32.to_ne_bytes());
    assert!(result.is_ok());
    assert_eq!(read_dynamic_u32(&world, e, type_id), 42);
}

#[test]
fn test_add_component_by_id_overwrite() {
    let mut world = World::new();
    let e = world.spawn();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    world.add_component_by_id(e, type_id, &1u32.to_ne_bytes()).unwrap();
    world.add_component_by_id(e, type_id, &9u32.to_ne_bytes()).unwrap();
    assert_eq!(read_dynamic_u32(&world, e, type_id), 9);
}

#[test]
fn byte_writes_reach_only_the_addressed_row() {
    let mut world = World::new();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let first = world.spawn();
    let second = world.spawn();
    let third = world.spawn();
    for (entity, value) in [(first, 1u32), (second, 2), (third, 3)] {
        world
            .add_component_by_id(entity, type_id, &value.to_ne_bytes())
            .unwrap();
    }

    world
        .get_component_bytes_mut_by_id(third, type_id)
        .expect("dynamic component")
        .copy_from_slice(&99u32.to_ne_bytes());

    assert_eq!(read_dynamic_u32(&world, first, type_id), 1);
    assert_eq!(read_dynamic_u32(&world, second, type_id), 2);
    assert_eq!(read_dynamic_u32(&world, third, type_id), 99);
}

#[test]
fn attachment_cursor_survives_updates_and_moves_but_changes_after_reattach() {
    let mut world = World::new();
    let entity = world.spawn();
    let component = register_dynamic_u32(&mut world, "Tracked");
    let sibling = register_dynamic_u32(&mut world, "Sibling");
    world
        .add_component_by_id(entity, component, &1u32.to_ne_bytes())
        .unwrap();
    let attached = world.component_added_at(entity, component).unwrap();
    world
        .add_component_by_id(entity, component, &2u32.to_ne_bytes())
        .unwrap();
    world.add_component_by_id(entity, sibling, &3u32.to_ne_bytes()).unwrap();
    assert_eq!(world.component_added_at(entity, component), Some(attached));
    world.remove_component_by_id(entity, component).unwrap();
    assert_eq!(world.component_added_at(entity, component), None);
    world
        .add_component_by_id(entity, component, &4u32.to_ne_bytes())
        .unwrap();
    assert!(world.component_added_at(entity, component).unwrap() > attached);
    world.despawn(entity);
    assert_eq!(world.component_added_at(entity, component), None);
}

#[test]
fn test_add_component_by_id_dead_entity() {
    let mut world = World::new();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let e = world.spawn();
    world.despawn(e);
    assert_eq!(
        world.add_component_by_id(e, type_id, &0u32.to_ne_bytes()),
        Err(DynamicComponentError::EntityDead)
    );
}

#[test]
fn test_add_component_by_id_unregistered_type() {
    let mut world = World::new();
    let e = world.spawn();
    let type_id = ComponentTypeId::next_dynamic();
    assert_eq!(
        world.add_component_by_id(e, type_id, &0u32.to_ne_bytes()),
        Err(DynamicComponentError::NotRegistered)
    );
}

#[test]
fn test_add_component_by_id_wrong_size() {
    let mut world = World::new();
    let e = world.spawn();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let buf = [0u8; 1];
    assert_eq!(
        world.add_component_by_id(e, type_id, &buf),
        Err(DynamicComponentError::SizeMismatch { expected: 4, actual: 1 })
    );
}

#[test]
fn test_add_component_by_id_typed_id() {
    let mut world = world_with_components();
    let entity = world.spawn();
    let type_id = ComponentTypeId::of::<Position>();
    assert_eq!(
        world.add_component_by_id(entity, type_id, &[0; core::mem::size_of::<Position>()]),
        Err(DynamicComponentError::NotByteAccessible)
    );
    assert!(world.get_component::<Position>(entity).is_none());
}

#[test]
fn add_components_by_id_uses_one_structural_transition() {
    let mut world = World::new();
    let entity = world.spawn();
    let first = register_dynamic_u32(&mut world, "First");
    let second = register_dynamic_u32(&mut world, "Second");
    let before = world.structural_epoch();
    let components = [(first, 1u32.to_ne_bytes()), (second, 2u32.to_ne_bytes())];
    let refs = [
        (first, components[0].1.as_slice()),
        (second, components[1].1.as_slice()),
    ];
    world.add_components_by_id(entity, &refs).unwrap();

    assert_eq!(world.structural_epoch(), before + 1);
    assert_eq!(read_dynamic_u32(&world, entity, first), 1);
    assert_eq!(read_dynamic_u32(&world, entity, second), 2);
}

#[test]
fn add_components_by_id_validation_is_atomic() {
    let mut world = world_with_components();
    let entity = world.spawn();
    let dynamic = register_dynamic_u32(&mut world, "Dynamic");
    let typed = ComponentTypeId::of::<Position>();
    let dynamic_bytes = 1u32.to_ne_bytes();
    let typed_bytes = [0; core::mem::size_of::<Position>()];
    let components = [(dynamic, dynamic_bytes.as_slice()), (typed, typed_bytes.as_slice())];
    assert_eq!(
        world.add_components_by_id(entity, &components),
        Err(DynamicComponentError::NotByteAccessible)
    );
    assert!(!world.has_component_by_id(entity, dynamic));
    assert!(world.get_component::<Position>(entity).is_none());
}

#[test]
fn add_components_by_id_rejects_duplicate_types_before_mutation() {
    let mut world = world_with_components();
    let entity = world.spawn();
    let id = register_dynamic_u32(&mut world, "Dynamic");
    let bytes = 1u32.to_ne_bytes();
    let descriptor = (id, bytes.as_slice());
    let result = world.add_components_by_id(entity, &[descriptor, descriptor]);

    assert_eq!(result, Err(DynamicComponentError::DuplicateComponent));
    assert!(!world.has_component_by_id(entity, id));
}

#[test]
fn add_components_by_id_keeps_single_ownership_when_add_hook_unwinds() {
    use core::panic::AssertUnwindSafe;
    use core::sync::atomic::{AtomicUsize, Ordering};
    use std::panic::catch_unwind;

    let mut world = World::new();
    let type_id = ComponentTypeId::next_dynamic();
    let drops = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&drops);
    let drop_fn = DropFn::new(Layout::new::<u32>(), move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
    });
    world
        .component_registry_mut()
        .register_by_id(type_id, Layout::new::<u32>(), Some(drop_fn), None, "DropTracked");
    world.on_add(
        type_id,
        ComponentHook {
            label: "panic_after_dynamic_transfer",
            callback: Arc::new(|_, _| panic!("hook panic")),
        },
    );
    let entity = world.spawn();
    let bytes = 7u32.to_ne_bytes();
    let descriptor = [(type_id, bytes.as_slice())];
    let result = catch_unwind(AssertUnwindSafe(|| world.add_components_by_id(entity, &descriptor)));

    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert_eq!(world.remove_component_by_id(entity, type_id), Ok(true));
    assert_eq!(drops.load(Ordering::SeqCst), 1);
}

#[test]
fn chunked_dynamic_changes_observe_mutable_query_writes() {
    let mut world = world_with_components();
    for index in 0..130 {
        let entity = world.spawn();
        world.add_component(
            entity,
            Position {
                x: index as f32,
                y: 0.0,
                z: 0.0,
            },
        );
    }
    let reader = crate::change_detection::ChangeReader::from_cursor(world.change_cursor());

    world.query_each_mut::<&mut Position, Active, ()>(|mut position| position.y = 1.0);

    let read = world.change_read(&reader);
    let changed = world
        .iter_component_changes_by_id(ComponentTypeId::of::<Position>(), read)
        .filter(|change| change.changed)
        .count();
    assert_eq!(changed, 130);
}

#[test]
fn test_remove_component_by_id_success() {
    let mut world = world_with_components();
    let e = world.spawn();
    let type_id = ComponentTypeId::of::<Position>();
    let pos = Position { x: 1.0, y: 2.0, z: 3.0 };
    world.add_component(e, pos);
    let result = world.remove_component_by_id(e, type_id);
    assert_eq!(result, Ok(true));
    assert!(world.get_component::<Position>(e).is_none());
}

#[test]
fn test_remove_component_by_id_not_present() {
    let mut world = world_with_components();
    let e = world.spawn();
    let type_id = ComponentTypeId::of::<Position>();
    let result = world.remove_component_by_id(e, type_id);
    assert_eq!(result, Ok(false));
}

#[test]
fn test_remove_component_by_id_dead_entity() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.despawn(e);
    let type_id = ComponentTypeId::of::<Position>();
    let result = world.remove_component_by_id(e, type_id);
    assert!(result.is_err());
}

#[test]
fn iter_component_by_id_finds_entities() {
    let mut world = world_with_components();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let e1 = world.spawn();
    let e2 = world.spawn();
    let e3 = world.spawn();

    world.add_component_by_id(e1, type_id, &1u32.to_ne_bytes()).unwrap();
    world.add_component_by_id(e2, type_id, &2u32.to_ne_bytes()).unwrap();
    world.add_component(e3, Velocity { x: 0.0, y: 0.0, z: 0.0 });

    let mut results = Vec::new();
    world.for_each_component_bytes(type_id, IncludeInactive, |entity, _| results.push(entity));

    assert_eq!(results.len(), 2);
    assert!(results.contains(&e1));
    assert!(results.contains(&e2));
    assert!(!results.contains(&e3));
}

#[test]
fn iter_component_by_id_reads_correct_data() {
    let mut world = World::new();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let e = world.spawn();
    world.add_component_by_id(e, type_id, &3u32.to_ne_bytes()).unwrap();

    let mut results = Vec::new();
    world.for_each_component_bytes(type_id, IncludeInactive, |entity, bytes| {
        results.push((entity, u32::from_ne_bytes(bytes[..4].try_into().expect("u32 row"))));
    });

    assert_eq!(results.len(), 1);
    assert_eq!(results[0], (e, 3));
}

#[test]
fn iter_component_by_id_empty_for_missing_type() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Position { x: 0.0, y: 0.0, z: 0.0 });

    let type_id = ComponentTypeId::next_dynamic();
    let mut results = Vec::new();
    world.for_each_component_bytes(type_id, IncludeInactive, |entity, _| results.push(entity));
    assert!(results.is_empty());
}

#[test]
fn iter_component_by_id_mut_modifies_data() {
    let mut world = World::new();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let e = world.spawn();
    world.add_component_by_id(e, type_id, &100u32.to_ne_bytes()).unwrap();

    let mut visits = 0;
    world.for_each_component_bytes_mut(type_id, IncludeInactive, |entity, bytes| {
        assert_eq!(entity, e);
        bytes.copy_from_slice(&42u32.to_ne_bytes());
        visits += 1;
    });
    assert_eq!(visits, 1);

    assert_eq!(read_dynamic_u32(&world, e, type_id), 42);
}

#[test]
fn iter_component_by_id_across_archetypes() {
    let mut world = world_with_components();
    let type_id = register_dynamic_u32(&mut world, "Dynamic");
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.add_component_by_id(e1, type_id, &1u32.to_ne_bytes()).unwrap();
    world.add_component_by_id(e2, type_id, &2u32.to_ne_bytes()).unwrap();
    world.add_component(e2, Velocity { x: 0.0, y: 0.0, z: 0.0 });

    let mut results = Vec::new();
    world.for_each_component_bytes(type_id, IncludeInactive, |entity, _| results.push(entity));

    assert_eq!(results.len(), 2);
    assert!(results.contains(&e1));
    assert!(results.contains(&e2));
}

#[test]
fn iter_component_by_id_dynamic_registration() {
    use core::alloc::Layout;

    // Test-only repr(C) POD blob standing in for a real dynamic component
    // (e.g. a script instance slot). The test only cares that an arbitrary
    // fixed-layout blob round-trips through add_component_by_id /
    // for_each_component_bytes -- it does not need the real script types.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct TestBlob {
        a: u64,
        b: u64,
        flag: u8,
        _pad: [u8; 7],
    }

    let mut world = World::new();
    let comp_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        comp_id,
        Layout::new::<TestBlob>(),
        None,
        Some(CloneFn::new(Layout::new::<TestBlob>(), |source, destination| {
            destination.copy_from_slice(source);
        })),
        "TestBlob",
    );

    let e = world.spawn();
    let blob = TestBlob {
        a: 42,
        b: 0x0001_0000_0005,
        flag: 1,
        _pad: [0; 7],
    };
    let mut bytes = [0u8; core::mem::size_of::<TestBlob>()];
    bytes[..8].copy_from_slice(&blob.a.to_ne_bytes());
    bytes[8..16].copy_from_slice(&blob.b.to_ne_bytes());
    bytes[16] = blob.flag;
    world.add_component_by_id(e, comp_id, &bytes).unwrap();

    let table = world
        .archetypes()
        .tables()
        .find(|table| table.has_component(comp_id))
        .expect("dynamic component table must exist");
    assert!(
        table
            .get_column(comp_id)
            .expect("dynamic column must exist")
            .as_any()
            .is::<crate::column::ByteColumn>()
    );

    let mut results = Vec::new();
    world.for_each_component_bytes(comp_id, IncludeInactive, |entity, bytes| {
        results.push((entity, bytes.to_vec()));
    });
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, e);

    assert_eq!(u64::from_ne_bytes(results[0].1[..8].try_into().unwrap()), 42);
    assert_eq!(results[0].1[16], 1);

    let snapshot = world.snapshot();
    let mut snapshot_results = Vec::new();
    snapshot.for_each_component_bytes(comp_id, IncludeInactive, |entity, bytes| {
        snapshot_results.push((entity, bytes.to_vec()));
    });
    assert_eq!(snapshot_results.len(), 1);
    assert_eq!(u64::from_ne_bytes(snapshot_results[0].1[..8].try_into().unwrap()), 42);
    assert_eq!(snapshot_results[0].1[16], 1);
    assert_ne!(results[0].1.as_ptr(), snapshot_results[0].1.as_ptr());
}

#[test]
fn entities_exclude_despawned() {
    let mut world = World::new();
    let e0 = world.spawn();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.despawn(e1);

    let alive: Vec<Entity> = world.entities().collect();
    assert_eq!(alive.len(), 2);
    assert!(alive.contains(&e0));
    assert!(!alive.contains(&e1));
    assert!(alive.contains(&e2));
}

#[test]
fn entities_include_recycled() {
    let mut world = World::new();
    let e0 = world.spawn();
    let e1 = world.spawn();

    world.despawn(e0);
    assert_eq!(world.entities().count(), 1);

    // Recycling the despawned slot should make the new entity appear alive.
    let e2 = world.spawn();
    assert_eq!(e2.index(), e0.index());
    assert_ne!(e2.generation(), e0.generation());

    let alive: Vec<Entity> = world.entities().collect();
    assert_eq!(alive.len(), 2);
    assert!(alive.contains(&e1));
    assert!(alive.contains(&e2));
    assert!(!alive.contains(&e0));
}

// -----------------------------------------------------------------------
// Component compatibility system tests
// -----------------------------------------------------------------------

#[test]
fn mutable_component_row_marks_only_present_components_changed() {
    let mut world = World::new();
    let entity = world.spawn();
    let present = register_dynamic_u32(&mut world, "Present");
    let absent = register_dynamic_u32(&mut world, "Absent");
    world.add_component_by_id(entity, present, &7u32.to_ne_bytes()).unwrap();
    let expected = world.component_row_by_id(entity, present).unwrap().as_ptr();
    assert_eq!(
        world.component_row_by_id(entity, present).unwrap().bytes(),
        Some(&7u32.to_ne_bytes()[..])
    );
    let reader = crate::ChangeReader::from_cursor(world.change_cursor());

    let pointer = world
        .component_row_mut_by_id(entity, present)
        .expect("present component")
        .as_mut_ptr();
    assert_eq!(pointer.cast_const(), expected);
    let change = world
        .component_change_by_id(entity, present, world.change_read(&reader))
        .unwrap();
    assert!(change.changed);
    assert!(!change.added);

    let before = world.change_cursor();
    assert!(world.component_row_mut_by_id(entity, absent).is_none());
    assert_eq!(world.change_cursor(), before);
    world.despawn(entity);
    assert!(world.component_row_mut_by_id(entity, present).is_none());
}
