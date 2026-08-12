use super::*;

#[test]
fn test_add_component_by_id_success() {
    let mut world = world_with_components();
    let e = world.spawn();
    let pos = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let type_id = ComponentTypeId::of::<Position>();
    let result = unsafe {
        world.add_component_by_id(
            e,
            type_id,
            &pos as *const Position as *const u8,
            std::mem::size_of::<Position>(),
        )
    };
    assert!(result.is_ok());
    assert_eq!(world.get_component::<Position>(e), Some(&pos));
}

#[test]
fn test_add_component_by_id_overwrite() {
    let mut world = world_with_components();
    let e = world.spawn();
    let type_id = ComponentTypeId::of::<Position>();
    let first = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let second = Position {
        x: 9.0,
        y: 8.0,
        z: 7.0,
    };
    unsafe {
        world
            .add_component_by_id(
                e,
                type_id,
                &first as *const Position as *const u8,
                std::mem::size_of::<Position>(),
            )
            .unwrap();
        world
            .add_component_by_id(
                e,
                type_id,
                &second as *const Position as *const u8,
                std::mem::size_of::<Position>(),
            )
            .unwrap();
    }
    assert_eq!(world.get_component::<Position>(e), Some(&second));
}

#[test]
fn test_add_component_by_id_dead_entity() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.despawn(e);
    let type_id = ComponentTypeId::of::<Position>();
    let pos = Position {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let result = unsafe {
        world.add_component_by_id(
            e,
            type_id,
            &pos as *const Position as *const u8,
            std::mem::size_of::<Position>(),
        )
    };
    assert!(result.is_err());
}

#[test]
fn test_add_component_by_id_unregistered_type() {
    let mut world = World::new();
    let e = world.spawn();
    let type_id = ComponentTypeId::of::<Position>();
    let pos = Position {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    let result = unsafe {
        world.add_component_by_id(
            e,
            type_id,
            &pos as *const Position as *const u8,
            std::mem::size_of::<Position>(),
        )
    };
    assert!(result.is_err());
}

#[test]
fn test_add_component_by_id_wrong_size() {
    let mut world = world_with_components();
    let e = world.spawn();
    let type_id = ComponentTypeId::of::<Position>();
    let buf = [0u8; 1];
    let result = unsafe { world.add_component_by_id(e, type_id, buf.as_ptr(), buf.len()) };
    assert!(result.is_err());
}

#[test]
fn add_components_by_id_uses_one_structural_transition() {
    let mut world = world_with_components();
    let entity = world.spawn();
    let position = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let velocity = Velocity {
        x: 4.0,
        y: 5.0,
        z: 6.0,
    };
    let before = world.structural_epoch();
    let components = [
        (
            ComponentTypeId::of::<Position>(),
            &position as *const Position as *const u8,
            std::mem::size_of::<Position>(),
        ),
        (
            ComponentTypeId::of::<Velocity>(),
            &velocity as *const Velocity as *const u8,
            std::mem::size_of::<Velocity>(),
        ),
    ];

    unsafe {
        world
            .add_components_by_id(entity, &components)
            .expect("validated component batch");
    }

    assert_eq!(world.structural_epoch(), before + 1);
    assert_eq!(world.get_component::<Position>(entity), Some(&position));
    assert_eq!(world.get_component::<Velocity>(entity), Some(&velocity));
}

#[test]
fn add_components_by_id_validation_is_atomic() {
    let mut world = world_with_components();
    let entity = world.spawn();
    let position = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let velocity = Velocity {
        x: 4.0,
        y: 5.0,
        z: 6.0,
    };
    let components = [
        (
            ComponentTypeId::of::<Position>(),
            &position as *const Position as *const u8,
            std::mem::size_of::<Position>(),
        ),
        (
            ComponentTypeId::of::<Velocity>(),
            &velocity as *const Velocity as *const u8,
            1,
        ),
    ];

    let result = unsafe { world.add_components_by_id(entity, &components) };

    assert_eq!(result, Err("data size mismatch"));
    assert!(world.get_component::<Position>(entity).is_none());
    assert!(world.get_component::<Velocity>(entity).is_none());
}

#[test]
fn add_components_by_id_rejects_duplicate_types_before_mutation() {
    let mut world = world_with_components();
    let entity = world.spawn();
    let position = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    let descriptor = (
        ComponentTypeId::of::<Position>(),
        &position as *const Position as *const u8,
        std::mem::size_of::<Position>(),
    );

    let result = unsafe { world.add_components_by_id(entity, &[descriptor, descriptor]) };

    assert_eq!(result, Err("component type appears more than once"));
    assert!(world.get_component::<Position>(entity).is_none());
}

#[test]
fn add_components_by_id_keeps_single_ownership_when_add_hook_unwinds() {
    use std::mem::ManuallyDrop;
    use std::panic::{catch_unwind, AssertUnwindSafe};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct DropTracked(Arc<AtomicUsize>);

    impl Drop for DropTracked {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let mut world = World::new();
    let type_id = world.register_component::<DropTracked>("DropTracked");
    world.on_add(
        type_id,
        ComponentHook {
            label: "panic_after_dynamic_transfer",
            callback: Arc::new(|_, _| panic!("hook panic")),
        },
    );
    let entity = world.spawn();
    let drops = Arc::new(AtomicUsize::new(0));
    let source = ManuallyDrop::new(DropTracked(drops.clone()));
    let descriptor = [(
        type_id,
        (&*source as *const DropTracked).cast::<u8>(),
        std::mem::size_of::<DropTracked>(),
    )];

    let result = catch_unwind(AssertUnwindSafe(|| unsafe {
        world.add_components_by_id(entity, &descriptor)
    }));

    assert!(result.is_err());
    assert_eq!(drops.load(Ordering::SeqCst), 0);
    assert!(world.remove_component::<DropTracked>(entity));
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

    world.query_each_mut::<&mut Position, ()>(|position| position.y = 1.0);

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
    let pos = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    unsafe {
        world
            .add_component_by_id(
                e,
                type_id,
                &pos as *const Position as *const u8,
                std::mem::size_of::<Position>(),
            )
            .unwrap();
    }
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
fn iter_component_by_id_finds_all_entities() {
    let mut world = world_with_components();
    let e1 = world.spawn();
    let e2 = world.spawn();
    let e3 = world.spawn();

    world.add_component(
        e1,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e3,
        Velocity {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let type_id = ComponentTypeId::of::<Position>();
    let results: Vec<(Entity, *const u8)> = world.iter_component_by_id(type_id).collect();

    assert_eq!(results.len(), 2);
    let entities: Vec<Entity> = results.iter().map(|(e, _)| *e).collect();
    assert!(entities.contains(&e1));
    assert!(entities.contains(&e2));
    assert!(!entities.contains(&e3));
}

#[test]
fn iter_component_by_id_reads_correct_data() {
    let mut world = world_with_components();
    let e = world.spawn();
    let pos = Position {
        x: 3.0,
        y: 4.0,
        z: 5.0,
    };
    world.add_component(e, pos);

    let type_id = ComponentTypeId::of::<Position>();
    let results: Vec<_> = world.iter_component_by_id(type_id).collect();

    assert_eq!(results.len(), 1);
    let read_pos = unsafe { &*(results[0].1 as *const Position) };
    assert_eq!(*read_pos, pos);
}

#[test]
fn iter_component_by_id_empty_for_missing_type() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let type_id = ComponentTypeId::of::<Health>();
    let results: Vec<_> = world.iter_component_by_id(type_id).collect();
    assert!(results.is_empty());
}

#[test]
fn iter_component_by_id_mut_modifies_data() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });

    let type_id = ComponentTypeId::of::<Health>();
    let results = world.iter_component_by_id_mut(type_id);
    assert_eq!(results.len(), 1);

    unsafe {
        let hp_ptr = results[0].1 as *mut Health;
        (*hp_ptr).hp = 42;
    }

    let health = world.get_component::<Health>(e).unwrap();
    assert_eq!(health.hp, 42);
}

#[test]
fn iter_component_by_id_across_archetypes() {
    let mut world = world_with_components();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.add_component(
        e1,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e2,
        Velocity {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let type_id = ComponentTypeId::of::<Position>();
    let results: Vec<_> = world.iter_component_by_id(type_id).collect();

    assert_eq!(results.len(), 2);
    let entities: Vec<Entity> = results.iter().map(|(e, _)| *e).collect();
    assert!(entities.contains(&e1));
    assert!(entities.contains(&e2));
}

#[test]
fn iter_component_by_id_dynamic_registration() {
    use std::alloc::Layout;

    // Test-only repr(C) POD blob standing in for a real dynamic component
    // (e.g. a script instance slot). The test only cares that an arbitrary
    // fixed-layout blob round-trips through add_component_by_id /
    // iter_component_by_id -- it does not need the real script types.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct TestBlob {
        a: u64,
        b: u64,
        flag: u8,
        _pad: [u8; 7],
    }

    unsafe fn clone_test_blob(source: *const u8, destination: *mut u8) {
        unsafe {
            destination
                .cast::<TestBlob>()
                .write(*source.cast::<TestBlob>());
        }
    }

    let mut world = World::new();
    let comp_id = ComponentTypeId::next_dynamic();
    // SAFETY: `TestBlob` is Send + Sync and the registration uses its exact
    // layout with no custom glue.
    unsafe {
        world.component_registry_mut().register_by_id(
            comp_id,
            Layout::new::<TestBlob>(),
            None,
            Some(clone_test_blob),
            "TestBlob",
        );
    }

    let e = world.spawn();
    let blob = TestBlob {
        a: 42,
        b: 0x0001_0000_0005,
        flag: 1,
        _pad: [0; 7],
    };
    unsafe {
        world
            .add_component_by_id(
                e,
                comp_id,
                &blob as *const TestBlob as *const u8,
                std::mem::size_of::<TestBlob>(),
            )
            .unwrap();
    }

    let table = world
        .archetypes()
        .tables_iter()
        .find(|table| table.has_component(comp_id))
        .expect("dynamic component table must exist");
    assert!(table
        .get_column(comp_id)
        .expect("dynamic column must exist")
        .as_any()
        .is::<crate::column::RawColumn>());

    let results: Vec<_> = world.iter_component_by_id(comp_id).collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, e);

    let read_blob = unsafe { &*(results[0].1 as *const TestBlob) };
    assert_eq!(read_blob.a, 42);
    assert_eq!(read_blob.flag, 1);

    let snapshot = world.snapshot();
    let snapshot_results: Vec<_> = snapshot.iter_component_by_id(comp_id).collect();
    assert_eq!(snapshot_results.len(), 1);
    let snapshot_blob = unsafe { &*snapshot_results[0].1.cast::<TestBlob>() };
    assert_eq!(snapshot_blob.a, 42);
    assert_eq!(snapshot_blob.flag, 1);
}

#[test]
fn all_entities_excludes_despawned() {
    let mut world = World::new();
    let e0 = world.spawn();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.despawn(e1);

    let alive: Vec<Entity> = world.all_entities().collect();
    assert_eq!(alive.len(), 2);
    assert!(alive.contains(&e0));
    assert!(!alive.contains(&e1));
    assert!(alive.contains(&e2));
}

#[test]
fn all_entities_includes_recycled() {
    let mut world = World::new();
    let e0 = world.spawn();
    let e1 = world.spawn();

    world.despawn(e0);
    assert_eq!(world.all_entities().count(), 1);

    // Recycling the despawned slot should make the new entity appear alive.
    let e2 = world.spawn();
    assert_eq!(e2.index(), e0.index());
    assert_ne!(e2.generation(), e0.generation());

    let alive: Vec<Entity> = world.all_entities().collect();
    assert_eq!(alive.len(), 2);
    assert!(alive.contains(&e1));
    assert!(alive.contains(&e2));
    assert!(!alive.contains(&e0));
}

// -----------------------------------------------------------------------
// Component compatibility system tests
// -----------------------------------------------------------------------
