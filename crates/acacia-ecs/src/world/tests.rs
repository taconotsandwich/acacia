use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
struct Position {
    x: f32,
    y: f32,
    z: f32,
}

impl crate::component::Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Velocity {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Health {
    hp: u32,
}

fn world_with_components() -> World {
    let mut world = World::new();
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    world
}

#[test]
fn spawn_returns_valid_entity() {
    let mut world = World::new();
    let e = world.spawn();
    assert_eq!(e.generation(), 1);
    assert_eq!(e.index(), 0);
}

#[test]
fn multiple_spawns_unique() {
    let mut world = World::new();
    let e0 = world.spawn();
    let e1 = world.spawn();
    let e2 = world.spawn();
    assert_ne!(e0.index(), e1.index());
    assert_ne!(e1.index(), e2.index());
    assert_ne!(e0.index(), e2.index());
}

#[test]
fn is_alive_true_for_live() {
    let mut world = World::new();
    let e = world.spawn();
    assert!(world.is_alive(e));
}

#[test]
fn is_alive_false_after_despawn() {
    let mut world = World::new();
    let e = world.spawn();
    world.despawn(e);
    assert!(!world.is_alive(e));
}

#[test]
fn despawn_recycles_index() {
    let mut world = World::new();
    let e1 = world.spawn();
    let idx = e1.index();
    world.despawn(e1);
    let e2 = world.spawn();
    assert_eq!(e2.index(), idx);
    assert_eq!(e2.generation(), 2);
}

#[test]
fn stale_handle_fails() {
    let mut world = World::new();
    let e1 = world.spawn();
    world.despawn(e1);
    let e2 = world.spawn();

    assert!(!world.is_alive(e1), "old handle must be stale");
    assert!(world.is_alive(e2), "recycled entity must be alive");
    assert_eq!(e1.index(), e2.index());
    assert_ne!(e1.generation(), e2.generation());
}

#[test]
fn freelist_lifo() {
    let mut world = World::new();
    let e0 = world.spawn();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.despawn(e0);
    world.despawn(e1);
    world.despawn(e2);

    // LIFO: e2 was pushed last, popped first.
    let r0 = world.spawn();
    let r1 = world.spawn();
    let r2 = world.spawn();

    assert_eq!(r0.index(), e2.index());
    assert_eq!(r1.index(), e1.index());
    assert_eq!(r2.index(), e0.index());
}

#[test]
fn entity_id_assignment() {
    let mut world = World::new();
    let e = world.spawn();
    let id = world.assign_id(e);
    assert_eq!(world.lookup_by_id(id), Some(e));
    assert_eq!(world.get_entity_id(e), Some(id));
}

#[test]
fn entity_id_removed_on_despawn() {
    let mut world = World::new();
    let e = world.spawn();
    let id = world.assign_id(e);
    world.despawn(e);
    assert_eq!(world.lookup_by_id(id), None);
}

#[test]
fn add_and_get_component() {
    let mut world = world_with_components();
    let e = world.spawn();
    let pos = Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    world.add_component(e, pos);
    assert_eq!(world.get_component::<Position>(e), Some(&pos));
}

#[test]
fn add_component_moves_archetype() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    let meta = world.entities[e.index() as usize];
    let table = world.archetypes.get(meta.archetype_id);
    let pos_tid = ComponentTypeId::of::<Position>();
    let vel_tid = ComponentTypeId::of::<Velocity>();
    assert!(table.has_component(pos_tid));
    assert!(table.has_component(vel_tid));
}

#[test]
fn remove_component_moves_archetype() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );
    world.add_component(
        e,
        Velocity {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
    );

    let removed = world.remove_component::<Position>(e);
    assert!(removed);
    assert!(world.get_component::<Position>(e).is_none());
    assert_eq!(
        world.get_component::<Velocity>(e),
        Some(&Velocity {
            x: 4.0,
            y: 5.0,
            z: 6.0
        })
    );
}

#[test]
fn get_component_mut_modifies() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });

    if let Some(h) = world.get_component_mut::<Health>(e) {
        h.hp = 50;
    }

    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 50 }));
}

#[test]
fn dynamic_component_pointer_lookup_is_entity_direct() {
    let mut world = world_with_components();
    let entity = world.spawn();
    world.add_component(entity, Health { hp: 75 });
    let health_type = ComponentTypeId::of::<Health>();

    let pointer = world
        .get_component_ptr_by_id(entity, health_type)
        .expect("Health pointer");
    let health = unsafe { &*(pointer as *const Health) };

    assert_eq!(health, &Health { hp: 75 });
    assert_eq!(
        world.get_component_ptr_by_id(entity, ComponentTypeId::of::<Velocity>()),
        None
    );
}

#[test]
fn multiple_entities_same_archetype() {
    let mut world = world_with_components();
    let e0 = world.spawn();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.add_component(
        e0,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e1,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e2,
        Position {
            x: 3.0,
            y: 0.0,
            z: 0.0,
        },
    );

    assert_eq!(
        world.get_component::<Position>(e0),
        Some(&Position {
            x: 1.0,
            y: 0.0,
            z: 0.0
        })
    );
    assert_eq!(
        world.get_component::<Position>(e1),
        Some(&Position {
            x: 2.0,
            y: 0.0,
            z: 0.0
        })
    );
    assert_eq!(
        world.get_component::<Position>(e2),
        Some(&Position {
            x: 3.0,
            y: 0.0,
            z: 0.0
        })
    );
}

#[test]
fn despawn_cleans_components() {
    let mut world = world_with_components();
    let e0 = world.spawn();
    let e1 = world.spawn();

    world.add_component(
        e0,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e1,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    // Both are in the same archetype.
    let meta0 = world.entities[e0.index() as usize];
    let archetype_id = meta0.archetype_id;
    assert_eq!(world.archetypes.get(archetype_id).len(), 2);

    world.despawn(e0);
    assert_eq!(world.archetypes.get(archetype_id).len(), 1);
}

#[test]
fn overwrite_existing_component() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    world.add_component(e, Health { hp: 42 });
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 42 }));
}

#[test]
fn despawn_reserved_entity_before_flush() {
    let mut world = World::new();
    let e = world.reserve_entity();
    assert!(world.is_alive(e));
    assert!(world.despawn(e));
    assert!(!world.is_alive(e));
}

#[test]
fn reserve_then_flush_then_despawn() {
    let mut world = World::new();
    let e = world.reserve_entity();
    world.flush_reserved_entity(e);
    assert!(world.is_alive(e));
    assert!(world.despawn(e));
    assert!(!world.is_alive(e));
}

#[test]
fn forged_entity_with_freed_generation_is_not_alive() {
    let mut world = World::new();
    let e = world.spawn();
    let index = e.index();
    assert!(world.despawn(e));

    let freed_generation = world.entities[index as usize].generation;
    let forged = Entity::new(index, freed_generation);
    assert!(
        !world.is_alive(forged),
        "despawned slots must stay dead until spawn marks them alive again"
    );
}

#[test]
fn reserved_entity_can_receive_component_before_flush() {
    let mut world = world_with_components();
    let e = world.reserve_entity();
    world.add_component(e, Health { hp: 7 });

    assert!(world.is_alive(e));
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 7 }));

    world.flush_reserved_entity(e);
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 7 }));
}

#[test]
fn flush_reserved_entity_double_call_is_noop() {
    let mut world = World::new();
    let e = world.reserve_entity();
    world.flush_reserved_entity(e);
    world.flush_reserved_entity(e);
    assert!(world.is_alive(e));
    assert_eq!(world.alive_count(), 1);
}

#[test]
fn assign_specific_id_and_lookup() {
    let mut world = World::new();
    let e = world.spawn();
    let id = Uuid::parse_str("12345678-1234-1234-1234-123456789abc").unwrap();
    world.assign_specific_id(e, id);
    assert_eq!(world.get_entity_id(e), Some(id));
    assert_eq!(world.lookup_by_id(id), Some(e));
}

#[test]
#[should_panic(expected = "UUID already in use")]
fn assign_specific_id_duplicate_panics() {
    let mut world = World::new();
    let e1 = world.spawn();
    let e2 = world.spawn();
    let id = Uuid::parse_str("12345678-1234-1234-1234-123456789abc").unwrap();
    world.assign_specific_id(e1, id);
    world.assign_specific_id(e2, id);
}

#[test]
#[should_panic(expected = "entity is not alive")]
fn assign_specific_id_dead_entity_panics() {
    let mut world = World::new();
    let e = world.spawn();
    world.despawn(e);
    let id = Uuid::parse_str("12345678-1234-1234-1234-123456789abc").unwrap();
    world.assign_specific_id(e, id);
}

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

    let mut world = World::new();
    let comp_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        comp_id,
        Layout::new::<TestBlob>(),
        None,
        None,
        "TestBlob",
    );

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

    let results: Vec<_> = world.iter_component_by_id(comp_id).collect();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].0, e);

    let read_blob = unsafe { &*(results[0].1 as *const TestBlob) };
    assert_eq!(read_blob.a, 42);
    assert_eq!(read_blob.flag, 1);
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

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Transform3D {
    x: f32,
    y: f32,
    z: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Camera {
    fov: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self { fov: 60.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[allow(dead_code)]
struct Light {
    intensity: f32,
}

/// Component A that requires B (for transitive / cycle tests).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CompA;

/// Component B that requires C (for transitive tests) or A (for cycle tests).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CompB;

/// Component C (leaf requirement).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct CompC;

#[derive(Debug, Clone, Copy, PartialEq)]
struct SharedRequired {
    value: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct RequiresSharedA;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct RequiresSharedB;

fn shared_required_default(value: i32) -> DefaultFn {
    Arc::new(move |buf| {
        let val = SharedRequired { value };
        let size = std::mem::size_of::<SharedRequired>();
        unsafe {
            let src = &val as *const SharedRequired as *const u8;
            buf.extend_from_slice(std::slice::from_raw_parts(src, size));
        }
    })
}

/// Set up a world where Camera requires Transform3D with Prevent policy.
fn world_with_camera_requires_transform() -> World {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Camera>("Camera");
    {
        let camera_tid = ComponentTypeId::of::<Camera>();
        let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Prevent);
    }
    world.component_registry_mut().rebuild_required_by();
    world
}

#[test]
fn resolve_requirements_direct() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();

    world.add_component(e, Camera { fov: 90.0 });

    assert_eq!(
        world.get_component::<Camera>(e),
        Some(&Camera { fov: 90.0 })
    );
    assert_eq!(
        world.get_component::<Transform3D>(e),
        Some(&Transform3D::default())
    );
}

#[test]
fn resolve_requirements_transitive() {
    let mut world = World::new();
    world.register_component::<CompA>("CompA");
    world.register_component::<CompB>("CompB");
    world.register_component::<CompC>("CompC");
    {
        let a_tid = ComponentTypeId::of::<CompA>();
        let info = world.component_registry_mut().get_mut(a_tid).unwrap();
        info.add_required::<CompB>("CompB", RemovalPolicy::Prevent);
    }
    {
        let b_tid = ComponentTypeId::of::<CompB>();
        let info = world.component_registry_mut().get_mut(b_tid).unwrap();
        info.add_required::<CompC>("CompC", RemovalPolicy::Prevent);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    world.add_component(e, CompA);

    assert!(world.get_component::<CompA>(e).is_some());
    assert!(world.get_component::<CompB>(e).is_some());
    assert!(world.get_component::<CompC>(e).is_some());
}

#[test]
fn resolve_requirements_already_present() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();

    // Add Transform3D first with specific values.
    let custom_t = Transform3D {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    };
    world.add_component(e, custom_t);

    // Now add Camera: Transform3D should NOT be overwritten.
    world.add_component(e, Camera { fov: 90.0 });

    assert_eq!(world.get_component::<Transform3D>(e), Some(&custom_t));
    assert_eq!(
        world.get_component::<Camera>(e),
        Some(&Camera { fov: 90.0 })
    );
}

#[test]
fn resolve_requirements_cycle() {
    let mut world = World::new();
    world.register_component::<CompA>("CompA");
    world.register_component::<CompB>("CompB");
    {
        let a_tid = ComponentTypeId::of::<CompA>();
        let info = world.component_registry_mut().get_mut(a_tid).unwrap();
        info.add_required::<CompB>("CompB", RemovalPolicy::Prevent);
    }
    {
        let b_tid = ComponentTypeId::of::<CompB>();
        let info = world.component_registry_mut().get_mut(b_tid).unwrap();
        info.add_required::<CompA>("CompA", RemovalPolicy::Prevent);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    // This must not infinite-loop.
    world.add_component(e, CompA);

    assert!(world.get_component::<CompA>(e).is_some());
    assert!(world.get_component::<CompB>(e).is_some());
}

#[test]
fn required_defaults_use_the_direct_requirement_edge() {
    let mut world = World::new();
    world.register_component::<SharedRequired>("SharedRequired");
    world.register_component::<RequiresSharedA>("RequiresSharedA");
    world.register_component::<RequiresSharedB>("RequiresSharedB");
    let shared_id = ComponentTypeId::of::<SharedRequired>();
    {
        let a_tid = ComponentTypeId::of::<RequiresSharedA>();
        let info = world.component_registry_mut().get_mut(a_tid).unwrap();
        info.add_required_by_id(
            shared_id,
            "SharedRequired",
            Some(shared_required_default(11)),
            RemovalPolicy::Prevent,
        );
    }
    {
        let b_tid = ComponentTypeId::of::<RequiresSharedB>();
        let info = world.component_registry_mut().get_mut(b_tid).unwrap();
        info.add_required_by_id(
            shared_id,
            "SharedRequired",
            Some(shared_required_default(22)),
            RemovalPolicy::Prevent,
        );
    }
    world.component_registry_mut().rebuild_required_by();

    let a_entity = world.spawn();
    world.add_component(a_entity, RequiresSharedA);
    assert_eq!(
        world.get_component::<SharedRequired>(a_entity),
        Some(&SharedRequired { value: 11 })
    );

    let b_entity = world.spawn();
    world.add_component(b_entity, RequiresSharedB);
    assert_eq!(
        world.get_component::<SharedRequired>(b_entity),
        Some(&SharedRequired { value: 22 })
    );
}

#[test]
fn single_transition_with_requirements() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();

    // Track the archetype before adding.
    let arch_before = world.entities[e.index() as usize].archetype_id;

    world.add_component(e, Camera { fov: 90.0 });

    let arch_after = world.entities[e.index() as usize].archetype_id;

    // The entity should now have exactly Camera and Transform3D.
    assert!(world.get_component::<Camera>(e).is_some());
    assert!(world.get_component::<Transform3D>(e).is_some());

    // Only ONE archetype transition: from empty to {Camera, Transform3D}.
    assert_ne!(arch_before, arch_after);

    let table = world.archetypes.get(arch_after);
    assert_eq!(table.component_types().len(), 2);
}

#[test]
fn removal_guard_prevent() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();
    world.add_component(e, Camera { fov: 90.0 });

    // Transform3D is required by Camera with Prevent policy: removal should fail.
    let removed = world.remove_component::<Transform3D>(e);
    assert!(!removed);

    // Both components should still be present.
    assert!(world.get_component::<Transform3D>(e).is_some());
    assert!(world.get_component::<Camera>(e).is_some());
}

#[test]
fn removal_guard_cascade() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Camera>("Camera");
    {
        let camera_tid = ComponentTypeId::of::<Camera>();
        let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Cascade);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    world.add_component(e, Camera { fov: 90.0 });

    assert!(world.get_component::<Camera>(e).is_some());
    assert!(world.get_component::<Transform3D>(e).is_some());

    // Removing Transform3D should cascade-remove Camera.
    let removed = world.remove_component::<Transform3D>(e);
    assert!(removed);

    assert!(world.get_component::<Transform3D>(e).is_none());
    assert!(world.get_component::<Camera>(e).is_none());
}

#[test]
fn removal_guard_warn() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    world.register_component::<Camera>("Camera");
    {
        let camera_tid = ComponentTypeId::of::<Camera>();
        let info = world.component_registry_mut().get_mut(camera_tid).unwrap();
        info.add_required::<Transform3D>("Transform3D", RemovalPolicy::Warn);
    }
    world.component_registry_mut().rebuild_required_by();

    let e = world.spawn();
    world.add_component(e, Camera { fov: 90.0 });

    // Removing Transform3D with Warn policy should succeed (just logs).
    let removed = world.remove_component::<Transform3D>(e);
    assert!(removed);

    assert!(world.get_component::<Transform3D>(e).is_none());
    // Camera remains.
    assert!(world.get_component::<Camera>(e).is_some());
}

#[test]
fn add_component_by_id_resolves_requirements() {
    let mut world = world_with_camera_requires_transform();
    let e = world.spawn();
    let camera = Camera { fov: 75.0 };
    let camera_tid = ComponentTypeId::of::<Camera>();

    let result = unsafe {
        world.add_component_by_id(
            e,
            camera_tid,
            &camera as *const Camera as *const u8,
            std::mem::size_of::<Camera>(),
        )
    };
    assert!(result.is_ok());

    assert_eq!(
        world.get_component::<Camera>(e),
        Some(&Camera { fov: 75.0 })
    );
    assert_eq!(
        world.get_component::<Transform3D>(e),
        Some(&Transform3D::default())
    );
}

#[test]
fn hooks_fire_on_add() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let counter = Arc::new(AtomicU32::new(0));
    let counter_clone = counter.clone();

    let pos_tid = ComponentTypeId::of::<Position>();
    world.on_add(
        pos_tid,
        ComponentHook {
            label: "test_add",
            callback: Arc::new(move |_world, _entity| {
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    assert_eq!(counter.load(Ordering::SeqCst), 1);
}

#[test]
fn hooks_fire_on_remove() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let counter = Arc::new(AtomicU32::new(0));
    let counter_clone = counter.clone();

    let pos_tid = ComponentTypeId::of::<Position>();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "test_remove",
            callback: Arc::new(move |_world, _entity| {
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    let removed = world.remove_component::<Position>(e);
    assert!(removed);

    assert_eq!(counter.load(Ordering::SeqCst), 1);
}

#[test]
fn despawn_observer_sees_component_before_removal() {
    use std::sync::Mutex;

    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 77 });

    let captured = Arc::new(Mutex::new(None));
    let cc = captured.clone();
    world.register_despawn_observer(move |w, ent| {
        // The observer must run while the entity's component storage is still
        // intact, so this read must succeed with the live value.
        *cc.lock().unwrap() = Some(w.get_component::<Health>(ent).map(|h| h.hp));
    });

    assert!(world.despawn(e));
    assert!(!world.is_alive(e));
    assert_eq!(*captured.lock().unwrap(), Some(Some(77)));
}

#[test]
fn despawn_observer_fires_for_recursive_subtree() {
    use crate::hierarchy::{Children, Parent};
    use std::sync::Mutex;

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let root = world.spawn();
    let child = world.spawn();
    let grandchild = world.spawn();
    world.set_parent(child, root);
    world.set_parent(grandchild, child);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = seen.clone();
    world.register_despawn_observer(move |_w, e| sc.lock().unwrap().push(e));

    world.despawn_recursive(root);

    let seen = seen.lock().unwrap();
    assert_eq!(
        seen.len(),
        3,
        "observer must fire for every node in the subtree"
    );
    assert!(seen.contains(&root));
    assert!(seen.contains(&child));
    assert!(seen.contains(&grandchild));
}

#[test]
fn despawn_observer_fires_on_delayed_destroy_tick() {
    use std::sync::Mutex;

    let mut world = World::new();
    let e = world.spawn();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = seen.clone();
    world.register_despawn_observer(move |_w, ent| sc.lock().unwrap().push(ent));

    world.push_delayed_destroy(e, 1.0);
    world.tick_delayed_destroys(0.5);
    assert!(world.is_alive(e), "timer has not elapsed yet");
    assert!(
        seen.lock().unwrap().is_empty(),
        "observer must not fire early"
    );

    world.tick_delayed_destroys(0.6);
    assert!(!world.is_alive(e), "timer elapsed, entity despawned");
    assert_eq!(seen.lock().unwrap().as_slice(), &[e]);
}

#[test]
fn despawn_observer_reentrant_despawn_is_safe() {
    use std::sync::Mutex;

    // An observer that synchronously despawns *another* entity must not corrupt
    // the in-progress despawn, and each entity must be observed exactly once.
    let mut world = world_with_components();
    let a = world.spawn();
    world.add_component(a, Health { hp: 1 });
    let b = world.spawn();
    world.add_component(b, Health { hp: 2 });

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sc = seen.clone();
    world.register_despawn_observer(move |w, e| {
        sc.lock().unwrap().push(e);
        if e == a && w.is_alive(b) {
            // Re-enter despawn from within the observer.
            w.despawn(b);
        }
    });

    assert!(world.despawn(a));
    assert!(!world.is_alive(a));
    assert!(
        !world.is_alive(b),
        "linked entity must be despawned re-entrantly"
    );

    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "each entity observed exactly once");
    assert!(seen.contains(&a));
    assert!(seen.contains(&b));
}

#[test]
fn despawn_observer_same_entity_reentry_fires_once() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let entity = world.spawn();
    world.add_component(entity, Health { hp: 7 });

    let calls = Arc::new(AtomicU32::new(0));
    let captured = calls.clone();
    world.register_despawn_observer(move |world, observed| {
        captured.fetch_add(1, Ordering::SeqCst);
        assert_eq!(observed, entity);
        assert!(world.is_alive(entity));
        assert!(!world.despawn(entity));
    });

    assert!(world.despawn(entity));
    assert!(!world.is_alive(entity));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn clone_observer_fires_with_source_and_cloned() {
    use std::sync::Mutex;

    let mut world = world_with_components();
    let source = world.spawn();
    world.add_component(source, Health { hp: 42 });

    let captured = Arc::new(Mutex::new(None));
    let cc = captured.clone();
    world.register_clone_observer(move |w, src, cloned| {
        // The observer runs after the clone's storage is populated: the cloned
        // component must already be readable here.
        let hp = w.get_component::<Health>(cloned).map(|h| h.hp);
        *cc.lock().unwrap() = Some((src, cloned, hp));
    });

    let cloned = world.clone_single_entity(source);
    let (seen_src, seen_cloned, seen_hp) = captured.lock().unwrap().expect("observer must fire");
    assert_eq!(seen_src, source);
    assert_eq!(seen_cloned, cloned);
    assert_eq!(seen_hp, Some(42));
}

#[test]
fn clone_observer_fires_per_entity_in_recursive_clone() {
    use crate::hierarchy::{Children, Parent};
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);

    let count = Arc::new(AtomicUsize::new(0));
    let cc = count.clone();
    world.register_clone_observer(move |_w, _src, _cloned| {
        cc.fetch_add(1, Ordering::SeqCst);
    });

    world
        .clone_entity_recursive(root, None, None)
        .expect("clone must succeed");
    assert_eq!(
        count.load(Ordering::SeqCst),
        2,
        "observer must fire once for the root and once for the child"
    );
}

#[test]
fn recursive_clone_scope_restores_across_nested_observer_clone() {
    use crate::hierarchy::{Children, Parent};
    use std::sync::Mutex;

    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");

    let outer_root = world.spawn();
    let outer_child = world.spawn();
    world.set_parent(outer_child, outer_root);
    let nested_root = world.spawn();
    let nested_child = world.spawn();
    world.set_parent(nested_child, nested_root);

    let nested_clone = Arc::new(Mutex::new(None));
    let captured_nested_clone = Arc::clone(&nested_clone);
    world.register_clone_observer(move |world, source, cloned| {
        assert_eq!(world.current_recursive_clone_target(source), Some(cloned));
        if source == outer_root {
            assert_eq!(
                world.current_recursive_clone_target(outer_root),
                Some(cloned)
            );
            let nested = world
                .clone_entity_recursive(nested_root, None, None)
                .expect("nested observer clone must succeed");
            assert_eq!(
                world.current_recursive_clone_target(outer_root),
                Some(cloned),
                "outer scope must be restored after nested clone"
            );
            assert_eq!(world.current_recursive_clone_target(nested_root), None);
            *captured_nested_clone.lock().unwrap() = Some(nested);
        } else if source == nested_root {
            assert_eq!(world.current_recursive_clone_target(outer_root), None);
            assert_eq!(
                world.current_recursive_clone_target(nested_root),
                Some(cloned)
            );
        }
    });

    let outer_clone = world
        .clone_entity_recursive(outer_root, None, None)
        .expect("outer clone must succeed");
    assert_ne!(outer_clone, outer_root);
    assert!(nested_clone.lock().unwrap().is_some());
    assert_eq!(world.current_recursive_clone_target(outer_root), None);
    assert_eq!(world.current_recursive_clone_target(nested_root), None);
}

#[test]
fn recursive_clone_scope_is_cleared_when_observer_panics() {
    let mut world = World::new();
    let source = world.spawn();
    world.register_clone_observer(move |world, observed, cloned| {
        assert_eq!(observed, source);
        assert_eq!(world.current_recursive_clone_target(source), Some(cloned));
        panic!("forced clone observer panic");
    });

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        world.clone_entity_recursive(source, None, None)
    }));
    assert!(result.is_err());
    assert_eq!(world.current_recursive_clone_target(source), None);
}

#[test]
fn keyed_clone_observer_registration_is_idempotent() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut world = world_with_components();
    let source = world.spawn();
    world.add_component(source, Health { hp: 9 });
    let calls = Arc::new(AtomicUsize::new(0));
    for _ in 0..2 {
        let calls = Arc::clone(&calls);
        world.register_clone_observer_once(ComponentTypeId::of::<Health>(), move |_, _, _| {
            calls.fetch_add(1, Ordering::SeqCst);
        });
    }

    let _ = world.clone_single_entity(source);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn clone_observers_not_carried_by_snapshot() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    // `snapshot()` deep-clones every column, so the entity's component needs
    // clone glue.
    let mut world = World::new();
    world.register_clonable_component::<OwnedData>("OwnedData");
    let source = world.spawn();
    world.add_component(source, OwnedData { values: vec![7] });

    let count = Arc::new(AtomicUsize::new(0));
    let cc = count.clone();
    world.register_clone_observer(move |_w, _src, _cloned| {
        cc.fetch_add(1, Ordering::SeqCst);
    });

    // A snapshot is a fresh world with no runtime wiring: cloning in it must not
    // fire the original world's observer. Entity handles are preserved across a
    // snapshot, so `source` is still valid in `snap`.
    let mut snap = world.snapshot();
    assert!(snap.is_alive(source));
    let _ = snap.clone_single_entity(source);
    assert_eq!(
        count.load(Ordering::SeqCst),
        0,
        "snapshot clone must not fire the parent world's observer"
    );

    // The original world still fires it.
    let _ = world.clone_single_entity(source);
    assert_eq!(count.load(Ordering::SeqCst), 1);
}

/// A heap-owning `Clone` component used to prove that `clone_single_entity`
/// deep-clones (rather than byte-aliasing) columns registered with clone glue.
#[derive(Debug, Clone, PartialEq)]
struct OwnedData {
    values: Vec<u32>,
}

#[test]
fn clonable_component_deep_clones_on_single_entity_clone() {
    let mut world = World::new();
    world.register_clonable_component::<OwnedData>("OwnedData");

    let source = world.spawn();
    world.add_component(
        source,
        OwnedData {
            values: vec![1, 2, 3],
        },
    );

    let cloned = world.clone_single_entity(source);

    // Mutating the source must not touch the clone: the clone owns an
    // independent heap allocation, not an aliased pointer.
    world
        .get_component_mut::<OwnedData>(source)
        .unwrap()
        .values
        .push(4);
    assert_eq!(
        world.get_component::<OwnedData>(cloned).unwrap().values,
        vec![1, 2, 3]
    );

    // Despawning the source must not free the clone's storage (no double-free /
    // use-after-free of an aliased pointer).
    assert!(world.despawn(source));
    assert_eq!(
        world.get_component::<OwnedData>(cloned).unwrap().values,
        vec![1, 2, 3]
    );
    assert!(world.despawn(cloned));
}

/// Helper types for the hook depth test. We need enough distinct component
/// types to chain 9+ hooks before any overwrite short-circuit stops the
/// recursion.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth0;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth1;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth2;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth3;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth4;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth5;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth6;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth7;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth8;
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Depth9;

#[test]
#[should_panic(expected = "component hook recursion limit exceeded")]
fn hook_depth_guard() {
    let mut world = World::new();
    world.register_component::<Depth0>("Depth0");
    world.register_component::<Depth1>("Depth1");
    world.register_component::<Depth2>("Depth2");
    world.register_component::<Depth3>("Depth3");
    world.register_component::<Depth4>("Depth4");
    world.register_component::<Depth5>("Depth5");
    world.register_component::<Depth6>("Depth6");
    world.register_component::<Depth7>("Depth7");
    world.register_component::<Depth8>("Depth8");
    world.register_component::<Depth9>("Depth9");

    // Chain: adding Depth0 -> hook adds Depth1 -> hook adds Depth2 -> ...
    // This chain is 10 levels deep, exceeding the limit of 8.
    let d1 = ComponentTypeId::of::<Depth0>();
    let d2 = ComponentTypeId::of::<Depth1>();
    let d3 = ComponentTypeId::of::<Depth2>();
    let d4 = ComponentTypeId::of::<Depth3>();
    let d5 = ComponentTypeId::of::<Depth4>();
    let d6 = ComponentTypeId::of::<Depth5>();
    let d7 = ComponentTypeId::of::<Depth6>();
    let d8 = ComponentTypeId::of::<Depth7>();
    let d9 = ComponentTypeId::of::<Depth8>();

    world.on_add(
        d1,
        ComponentHook {
            label: "d0->d1",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth1);
            }),
        },
    );
    world.on_add(
        d2,
        ComponentHook {
            label: "d1->d2",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth2);
            }),
        },
    );
    world.on_add(
        d3,
        ComponentHook {
            label: "d2->d3",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth3);
            }),
        },
    );
    world.on_add(
        d4,
        ComponentHook {
            label: "d3->d4",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth4);
            }),
        },
    );
    world.on_add(
        d5,
        ComponentHook {
            label: "d4->d5",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth5);
            }),
        },
    );
    world.on_add(
        d6,
        ComponentHook {
            label: "d5->d6",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth6);
            }),
        },
    );
    world.on_add(
        d7,
        ComponentHook {
            label: "d6->d7",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth7);
            }),
        },
    );
    world.on_add(
        d8,
        ComponentHook {
            label: "d7->d8",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth8);
            }),
        },
    );
    world.on_add(
        d9,
        ComponentHook {
            label: "d8->d9",
            callback: Arc::new(|w, e| {
                w.add_component(e, Depth9);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(e, Depth0);
}

// -----------------------------------------------------------------------
// Entity destruction lifecycle tests
// -----------------------------------------------------------------------

#[test]
fn despawn_fires_on_remove_hooks() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();
    let counter = Arc::new(AtomicU32::new(0));

    let counter_clone = counter.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "count_remove",
            callback: Arc::new(move |_w, _e| {
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );

    world.despawn(e);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        1,
        "on_remove hook should fire once during despawn"
    );
}

#[test]
fn despawn_fires_hooks_for_all_components() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();
    let vel_tid = ComponentTypeId::of::<Velocity>();

    let pos_count = Arc::new(AtomicU32::new(0));
    let vel_count = Arc::new(AtomicU32::new(0));

    let pc = pos_count.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "count_pos",
            callback: Arc::new(move |_w, _e| {
                pc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let vc = vel_count.clone();
    world.on_remove(
        vel_tid,
        ComponentHook {
            label: "count_vel",
            callback: Arc::new(move |_w, _e| {
                vc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_component(
        e,
        Velocity {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        },
    );

    world.despawn(e);
    assert_eq!(
        pos_count.load(Ordering::SeqCst),
        1,
        "Position on_remove should fire"
    );
    assert_eq!(
        vel_count.load(Ordering::SeqCst),
        1,
        "Velocity on_remove should fire"
    );
}

#[test]
fn despawn_hooks_fire_after_data_dropped() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();

    let hook_fired = Arc::new(AtomicU32::new(0));
    let data_was_none = Arc::new(AtomicU32::new(0));

    let fired_clone = hook_fired.clone();
    let none_clone = data_was_none.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "verify_data_gone",
            callback: Arc::new(move |w, e| {
                fired_clone.fetch_add(1, Ordering::SeqCst);
                // The hook fires after swap_remove_row, so the entity's
                // component data should NOT be readable.
                if w.get_component::<Position>(e).is_none() {
                    none_clone.fetch_add(1, Ordering::SeqCst);
                }
            }),
        },
    );

    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 42.0,
            y: 0.0,
            z: 0.0,
        },
    );

    world.despawn(e);
    assert_eq!(
        hook_fired.load(Ordering::SeqCst),
        1,
        "on_remove hook should fire once during despawn"
    );
    assert_eq!(
        data_was_none.load(Ordering::SeqCst),
        1,
        "component data should not be readable after despawn (per spec)"
    );
}

#[test]
fn despawn_no_hooks_for_empty_archetype() {
    use std::sync::atomic::{AtomicU32, Ordering};

    let mut world = world_with_components();
    let pos_tid = ComponentTypeId::of::<Position>();
    let counter = Arc::new(AtomicU32::new(0));

    let cc = counter.clone();
    world.on_remove(
        pos_tid,
        ComponentHook {
            label: "should_not_fire",
            callback: Arc::new(move |_w, _e| {
                cc.fetch_add(1, Ordering::SeqCst);
            }),
        },
    );

    // Spawn an entity with no components and despawn it.
    let e = world.spawn();
    world.despawn(e);
    assert_eq!(
        counter.load(Ordering::SeqCst),
        0,
        "no hooks should fire for entities with no components"
    );
}

// -- snapshot resource cloning tests --

#[derive(Debug, Clone, PartialEq)]
struct GameConfig {
    difficulty: u32,
    name: String,
}
impl Resource for GameConfig {}

// Non-Clone resource to verify snapshot skips it.
struct GpuDevice {
    _handle: u64,
}
impl Resource for GpuDevice {}

#[test]
fn snapshot_skips_all_resources() {
    let mut world = world_with_components();
    world.insert_resource(GpuDevice { _handle: 99 });
    world.insert_resource_cloneable(GameConfig {
        difficulty: 3,
        name: "hard".to_string(),
    });

    let snap = world.snapshot();
    // Snapshot should not clone any resources, even cloneable ones.
    assert!(snap.get_resource::<GpuDevice>().is_none());
    assert!(snap.get_resource::<GameConfig>().is_none());
}

// ------------------------------------------------------------------
// Multi-instance component tests
// ------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
struct Collider {
    radius: f32,
}

fn world_with_collider() -> World {
    let mut world = World::new();
    world.register_component::<Collider>("Collider");
    world
}

#[test]
fn add_instance_first_uses_base() {
    let mut world = world_with_collider();
    let e = world.spawn();
    let idx = world.add_instance(e, Collider { radius: 1.0 });
    assert_eq!(idx, 0);
    // Should be accessible via normal get_component.
    assert_eq!(
        world.get_component::<Collider>(e),
        Some(&Collider { radius: 1.0 })
    );
}

#[test]
fn add_multiple_instances() {
    let mut world = world_with_collider();
    let e = world.spawn();
    let i0 = world.add_instance(e, Collider { radius: 1.0 });
    let i1 = world.add_instance(e, Collider { radius: 2.0 });
    let i2 = world.add_instance(e, Collider { radius: 3.0 });
    assert_eq!(i0, 0);
    assert_eq!(i1, 1);
    assert_eq!(i2, 2);

    let instances = world.get_instances::<Collider>(e);
    assert_eq!(instances.len(), 3);
    assert_eq!(instances[0], &Collider { radius: 1.0 });
    assert_eq!(instances[1], &Collider { radius: 2.0 });
    assert_eq!(instances[2], &Collider { radius: 3.0 });
}

#[test]
fn get_instances_single_returns_one() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_component(e, Collider { radius: 5.0 });

    let instances = world.get_instances::<Collider>(e);
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0], &Collider { radius: 5.0 });
}

#[test]
fn get_instances_none_returns_empty() {
    let mut world = world_with_collider();
    let e = world.spawn();
    let instances = world.get_instances::<Collider>(e);
    assert!(instances.is_empty());
}

#[test]
fn remove_extra_instance() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });
    world.add_instance(e, Collider { radius: 3.0 });

    // Remove extra_index 0 (the 2nd overall instance, radius 2.0).
    // Side-table uses swap-remove: radius 3.0 moves to index 0.
    assert!(world.remove_instance::<Collider>(e, 0));

    let instances = world.get_instances::<Collider>(e);
    assert_eq!(instances.len(), 2);
    assert_eq!(instances[0], &Collider { radius: 1.0 }); // base unchanged
    assert_eq!(instances[1], &Collider { radius: 3.0 }); // swapped from end
}

#[test]
fn remove_instance_out_of_range() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    assert!(!world.remove_instance::<Collider>(e, 0)); // no extras
    assert!(!world.remove_instance::<Collider>(e, 5)); // out of range
}

#[test]
fn despawn_cleans_multi_instances() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });

    world.despawn(e);

    let base_id = ComponentTypeId::of::<Collider>();
    assert_eq!(world.multi_instance_map().extra_count(e, base_id), 0);
}

#[test]
fn iter_all_instances_across_entities() {
    let mut world = world_with_collider();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.add_instance(e1, Collider { radius: 1.0 });
    world.add_instance(e1, Collider { radius: 2.0 });
    world.add_instance(e2, Collider { radius: 3.0 });

    let all = world.iter_all_instances::<Collider>();
    assert_eq!(all.len(), 3);

    // Check that all values are present (order may vary).
    let radii: Vec<f32> = all.iter().map(|(_, c)| c.radius).collect();
    assert!(radii.contains(&1.0));
    assert!(radii.contains(&2.0));
    assert!(radii.contains(&3.0));
}

#[test]
fn multi_instance_on_add_hooks_fire() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    let mut world = world_with_collider();
    let counter = Arc::new(AtomicU32::new(0));
    let c = counter.clone();
    world.on_add(
        ComponentTypeId::of::<Collider>(),
        ComponentHook {
            label: "count_colliders",
            callback: Arc::new(move |_world, _entity| {
                c.fetch_add(1, Ordering::Relaxed);
            }),
        },
    );

    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 }); // fires hook (base add)
    world.add_instance(e, Collider { radius: 2.0 }); // fires hook (extra -> base type)

    assert_eq!(counter.load(Ordering::Relaxed), 2);
}

#[test]
fn multi_instance_on_remove_hooks_fire_on_despawn() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    let mut world = world_with_collider();
    let counter = Arc::new(AtomicU32::new(0));
    let c = counter.clone();
    world.on_remove(
        ComponentTypeId::of::<Collider>(),
        ComponentHook {
            label: "count_removes",
            callback: Arc::new(move |_world, _entity| {
                c.fetch_add(1, Ordering::Relaxed);
            }),
        },
    );

    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });

    world.despawn(e);

    // Should fire: once for extras, once for base archetype removal.
    assert_eq!(counter.load(Ordering::Relaxed), 2);
}

#[test]
fn remove_base_component_cleans_extras() {
    let mut world = world_with_collider();
    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });
    world.add_instance(e, Collider { radius: 3.0 });

    // Removing the base should also remove all extras.
    world.remove_component::<Collider>(e);

    assert!(world.get_component::<Collider>(e).is_none());
    let base_id = ComponentTypeId::of::<Collider>();
    assert_eq!(world.multi_instance_map().extra_count(e, base_id), 0);
}

#[test]
fn no_archetype_change_for_extras() {
    let mut world = world_with_collider();
    world.register_component::<Position>("Position");
    let e = world.spawn();
    world.add_component(
        e,
        Position {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    );
    world.add_instance(e, Collider { radius: 1.0 });

    let meta_before = world.entity_meta(e);

    // Adding extras should NOT change the archetype.
    world.add_instance(e, Collider { radius: 2.0 });
    world.add_instance(e, Collider { radius: 3.0 });

    let meta_after = world.entity_meta(e);
    assert_eq!(meta_before.archetype_id, meta_after.archetype_id);
}

#[test]
fn multi_instance_on_remove_hooks_fire_on_remove_instance() {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::Arc;

    let mut world = world_with_collider();
    let counter = Arc::new(AtomicU32::new(0));
    let c = counter.clone();
    world.on_remove(
        ComponentTypeId::of::<Collider>(),
        ComponentHook {
            label: "count_removes",
            callback: Arc::new(move |_world, _entity| {
                c.fetch_add(1, Ordering::Relaxed);
            }),
        },
    );

    let e = world.spawn();
    world.add_instance(e, Collider { radius: 1.0 });
    world.add_instance(e, Collider { radius: 2.0 });

    world.remove_instance::<Collider>(e, 0);

    assert_eq!(counter.load(Ordering::Relaxed), 1);
}

// ---------------------------------------------------------------------------
// Structural epoch
//
// The epoch is a validity token for raw component pointers handed across the
// FFI boundary. The contract these tests pin down: it bumps on every op that
// can relocate component storage (spawn, flush, despawn, add/remove-driven
// archetype migration, clone) and stays put on pure value writes and reads.
// Conservative over-bumping is acceptable; a missed bump would be a UAF.
// ---------------------------------------------------------------------------

#[test]
fn structural_epoch_starts_at_zero() {
    let world = World::new();
    assert_eq!(world.structural_epoch(), 0);
}

#[test]
fn spawn_bumps_structural_epoch() {
    let mut world = World::new();
    let before = world.structural_epoch();
    world.spawn();
    assert!(
        world.structural_epoch() > before,
        "spawn must advance the structural epoch"
    );
    let mid = world.structural_epoch();
    world.spawn();
    assert!(
        world.structural_epoch() > mid,
        "each spawn advances the epoch again"
    );
}

#[test]
fn despawn_bumps_structural_epoch() {
    let mut world = World::new();
    let e = world.spawn();
    let before = world.structural_epoch();
    assert!(world.despawn(e));
    assert!(
        world.structural_epoch() > before,
        "despawn must advance the structural epoch"
    );
}

#[test]
fn despawn_of_dead_entity_does_not_bump() {
    let mut world = World::new();
    let e = world.spawn();
    world.despawn(e);
    let before = world.structural_epoch();
    // Second despawn is a no-op: the entity is already dead, no storage moves.
    assert!(!world.despawn(e));
    assert_eq!(
        world.structural_epoch(),
        before,
        "a no-op despawn must not move the epoch"
    );
}

#[test]
fn add_component_structural_move_bumps_epoch() {
    let mut world = world_with_components();
    let e = world.spawn();
    let before = world.structural_epoch();
    world.add_component(e, Health { hp: 100 });
    assert!(
        world.structural_epoch() > before,
        "gaining a component migrates archetypes and must bump"
    );
}

#[test]
fn add_component_inplace_overwrite_does_not_bump() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    // Now the entity already has Health; re-adding overwrites in place with no
    // archetype migration, so no pointer can be invalidated.
    let before = world.structural_epoch();
    world.add_component(e, Health { hp: 7 });
    assert_eq!(
        world.structural_epoch(),
        before,
        "in-place component overwrite is a value write, not a structural change"
    );
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 7 }));
}

#[test]
fn remove_component_bumps_epoch() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    let before = world.structural_epoch();
    assert!(world.remove_component::<Health>(e));
    assert!(
        world.structural_epoch() > before,
        "losing a component migrates archetypes and must bump"
    );
}

#[test]
fn component_value_write_does_not_bump() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    let before = world.structural_epoch();
    if let Some(h) = world.get_component_mut::<Health>(e) {
        h.hp = 50;
    }
    assert_eq!(
        world.structural_epoch(),
        before,
        "mutating a component's bytes in place must not move the epoch"
    );
    assert_eq!(world.get_component::<Health>(e), Some(&Health { hp: 50 }));
}

#[test]
fn reads_do_not_bump_epoch() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });
    let before = world.structural_epoch();
    let _ = world.get_component::<Health>(e);
    let _ = world.is_alive(e);
    let _ = world.all_entities().count();
    assert_eq!(
        world.structural_epoch(),
        before,
        "pure reads must never move the epoch"
    );
}

#[test]
fn reserve_entity_does_not_bump_but_flush_does() {
    let mut world = world_with_components();
    let before = world.structural_epoch();
    let e = world.reserve_entity();
    assert_eq!(
        world.structural_epoch(),
        before,
        "reserving only touches the entity allocator, not archetype columns"
    );
    world.flush_reserved_entity(e);
    assert!(
        world.structural_epoch() > before,
        "flushing inserts the reserved entity into a column and must bump"
    );
}

#[test]
fn flush_reserved_entity_second_call_does_not_bump() {
    let mut world = world_with_components();
    let e = world.reserve_entity();
    world.flush_reserved_entity(e);
    let before = world.structural_epoch();
    // Already flushed: no column mutation on the repeat call.
    world.flush_reserved_entity(e);
    assert_eq!(
        world.structural_epoch(),
        before,
        "a redundant flush is a no-op and must not bump"
    );
}

#[test]
fn clone_single_entity_bumps_epoch() {
    let mut world = world_with_components();
    let source = world.spawn();
    world.add_component(
        source,
        Position {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        },
    );
    let before = world.structural_epoch();
    let _cloned = world.clone_single_entity(source);
    assert!(
        world.structural_epoch() > before,
        "cloning spawns a new entity and populates its columns, so it must bump"
    );
}

#[test]
fn first_add_instance_bumps_but_side_table_extra_does_not() {
    let mut world = world_with_collider();
    let e = world.spawn();

    // First instance routes through the normal add_component path (archetype
    // column), which relocates storage and must bump.
    let before_first = world.structural_epoch();
    world.add_instance(e, Collider { radius: 1.0 });
    assert!(
        world.structural_epoch() > before_first,
        "the first instance lands in an archetype column and must bump"
    );

    // Subsequent instances live in the multi-instance side table, which never
    // touches archetype columns, so no archetype-backed pointer is invalidated.
    let before_extra = world.structural_epoch();
    world.add_instance(e, Collider { radius: 2.0 });
    assert_eq!(
        world.structural_epoch(),
        before_extra,
        "extra instances go to the side table and must not bump the archetype epoch"
    );
}

#[test]
fn raw_component_pointer_is_stable_while_epoch_unchanged() {
    use std::alloc::Layout;

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct FieldBlob {
        a: u64,
        b: u32,
        flag: u8,
        _pad: [u8; 3],
    }

    let mut world = World::new();
    let comp_id = ComponentTypeId::next_dynamic();
    world.component_registry_mut().register_by_id(
        comp_id,
        Layout::new::<FieldBlob>(),
        None,
        None,
        "FieldBlob",
    );

    let e = world.spawn();
    let blob = FieldBlob {
        a: 42,
        b: 7,
        flag: 1,
        _pad: [0; 3],
    };
    unsafe {
        world
            .add_component_by_id(
                e,
                comp_id,
                &blob as *const FieldBlob as *const u8,
                std::mem::size_of::<FieldBlob>(),
            )
            .unwrap();
    }

    // Fetch the raw pointer and record the epoch it was valid against.
    let epoch_at_fetch = world.structural_epoch();
    let ptr = unsafe { world.get_component_ptr_mut_by_id(e, comp_id) }.expect("blob present");

    // The pointer must genuinely address the field bytes.
    unsafe {
        let view = &*(ptr as *const FieldBlob);
        assert_eq!(view.a, 42);
        assert_eq!(view.b, 7);
        assert_eq!(view.flag, 1);
    }

    // A value write through the pointer is not a structural op: the epoch holds
    // and the same pointer keeps addressing the same bytes.
    unsafe {
        (*(ptr as *mut FieldBlob)).a = 99;
    }
    assert_eq!(
        world.structural_epoch(),
        epoch_at_fetch,
        "writing through the pointer must not move the epoch"
    );
    let ptr_again =
        unsafe { world.get_component_ptr_mut_by_id(e, comp_id) }.expect("blob still present");
    assert_eq!(
        ptr, ptr_again,
        "with the epoch unchanged the storage has not moved, so the pointer is stable"
    );
    unsafe {
        assert_eq!((*(ptr_again as *const FieldBlob)).a, 99);
    }

    // A structural op (spawning another entity) advances the epoch, signalling
    // any holder that a cached pointer must be re-fetched before use.
    world.spawn();
    assert!(
        world.structural_epoch() > epoch_at_fetch,
        "a structural op after the fetch must advance the epoch so holders re-fetch"
    );
}
