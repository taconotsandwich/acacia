use super::*;
use crate::world_access::WorldAccess;
use acacia_core::engine::EntityBits;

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
    assert!(!world.is_stale_entity(e1));
    assert!(!world.is_stale_entity(Entity::PLACEHOLDER));
    assert!(!world.is_stale_entity(Entity::new(999, 1)));
    assert!(world.is_stale_entity(Entity::new(e1.index(), e1.generation() + 1)));

    world.despawn(e1);
    assert!(world.is_stale_entity(e1));
    let e2 = world.spawn();

    assert!(!world.is_alive(e1), "old handle must be stale");
    assert!(world.is_stale_entity(e1));
    assert!(world.is_alive(e2), "recycled entity must be alive");
    assert!(!world.is_stale_entity(e2));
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
    let pos = Position { x: 1.0, y: 2.0, z: 3.0 };
    world.add_component(e, pos);
    assert_eq!(world.get_component::<Position>(e).as_deref(), Some(&pos));
}

#[test]
fn add_component_moves_archetype() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Position { x: 1.0, y: 0.0, z: 0.0 });
    world.add_component(e, Velocity { x: 0.0, y: 1.0, z: 0.0 });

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
    world.add_component(e, Position { x: 1.0, y: 2.0, z: 3.0 });
    world.add_component(e, Velocity { x: 4.0, y: 5.0, z: 6.0 });

    let removed = world.remove_component::<Position>(e);
    assert!(removed);
    assert!(world.get_component::<Position>(e).is_none());
    assert_eq!(
        world.get_component::<Velocity>(e).as_deref(),
        Some(&Velocity { x: 4.0, y: 5.0, z: 6.0 })
    );
}

#[test]
fn get_component_mut_modifies() {
    let mut world = world_with_components();
    let e = world.spawn();
    world.add_component(e, Health { hp: 100 });

    if let Some(mut h) = world.get_component_mut::<Health>(e) {
        h.hp = 50;
    }

    assert_eq!(world.get_component::<Health>(e).as_deref(), Some(&Health { hp: 50 }));
}

#[test]
fn dynamic_component_pointer_lookup_is_entity_direct() {
    let mut world = World::new();
    let health_type = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_by_id(health_type, core::alloc::Layout::new::<u32>(), None, None, "Health");
    let entity = world.spawn();
    world
        .add_component_by_id(entity, health_type, &75u32.to_ne_bytes())
        .unwrap();

    let bytes = world
        .get_component_bytes_by_id(entity, health_type)
        .expect("Health bytes");
    let health = u32::from_ne_bytes(bytes[..4].try_into().expect("u32 row"));

    assert_eq!(health, 75);
    assert!(!world.has_component_by_id(entity, ComponentTypeId::of::<Velocity>()));
    assert!(
        world
            .component_row_by_id(entity, ComponentTypeId::of::<Velocity>())
            .is_none()
    );
}

#[test]
fn multiple_entities_same_archetype() {
    let mut world = world_with_components();
    let e0 = world.spawn();
    let e1 = world.spawn();
    let e2 = world.spawn();

    world.add_component(e0, Position { x: 1.0, y: 0.0, z: 0.0 });
    world.add_component(e1, Position { x: 2.0, y: 0.0, z: 0.0 });
    world.add_component(e2, Position { x: 3.0, y: 0.0, z: 0.0 });

    assert_eq!(
        world.get_component::<Position>(e0).as_deref(),
        Some(&Position { x: 1.0, y: 0.0, z: 0.0 })
    );
    assert_eq!(
        world.get_component::<Position>(e1).as_deref(),
        Some(&Position { x: 2.0, y: 0.0, z: 0.0 })
    );
    assert_eq!(
        world.get_component::<Position>(e2).as_deref(),
        Some(&Position { x: 3.0, y: 0.0, z: 0.0 })
    );
}

#[test]
fn despawn_cleans_components() {
    let mut world = world_with_components();
    let e0 = world.spawn();
    let e1 = world.spawn();

    world.add_component(e0, Position { x: 1.0, y: 0.0, z: 0.0 });
    world.add_component(e1, Position { x: 2.0, y: 0.0, z: 0.0 });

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
    assert_eq!(world.get_component::<Health>(e).as_deref(), Some(&Health { hp: 42 }));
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
    assert_eq!(world.get_component::<Health>(e).as_deref(), Some(&Health { hp: 7 }));

    world.flush_reserved_entity(e);
    assert_eq!(world.get_component::<Health>(e).as_deref(), Some(&Health { hp: 7 }));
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
fn pending_shared_reservation_is_visible_to_entity_readers() {
    let mut world = World::new();
    let entity = {
        let cell = WorldAccess::from_world(&mut world);
        cell.reserve_entity()
    };

    assert!(world.entities.is_empty());
    assert!(world.is_alive(entity));
    assert_eq!(world.alive_count(), 1);
    assert_eq!(world.entities().collect::<Vec<_>>(), vec![entity]);
}

#[test]
fn pending_shared_reservation_flushes_like_mutable_reservation() {
    let mut shared_world = World::new();
    let shared_entity = {
        let cell = WorldAccess::from_world(&mut shared_world);
        cell.reserve_entity()
    };
    shared_world.flush_reserved_entity(shared_entity);

    let mut mutable_world = World::new();
    let mutable_entity = mutable_world.reserve_entity();
    mutable_world.flush_reserved_entity(mutable_entity);

    assert_eq!(shared_entity, mutable_entity);
    assert_eq!(shared_world.alive_count(), mutable_world.alive_count());
    assert_eq!(shared_world.entities.len(), mutable_world.entities.len());
    let shared_meta = shared_world.entities[shared_entity.index() as usize];
    let mutable_meta = mutable_world.entities[mutable_entity.index() as usize];
    assert_eq!(shared_meta.generation, mutable_meta.generation);
    assert_eq!(shared_meta.alive, mutable_meta.alive);
    assert_eq!(shared_meta.archetype_id, mutable_meta.archetype_id);
    assert_eq!(shared_meta.row, mutable_meta.row);
}

#[test]
fn shared_reservation_does_not_recycle_freed_index() {
    let mut world = World::new();
    let freed = world.spawn();
    assert!(world.despawn(freed));

    let shared = {
        let cell = WorldAccess::from_world(&mut world);
        cell.reserve_entity()
    };

    assert_ne!(shared.index(), freed.index());
    let recycled = world.reserve_entity();
    assert_eq!(recycled.index(), freed.index());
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
fn giving_an_id_is_stamped_and_reading_one_is_not() {
    let mut world = World::new();
    let first = world.spawn();
    let second = world.spawn();
    let before = world.entity_ids_changed_at();

    world.assign_id(first);
    let assigned = world.entity_ids_changed_at();
    assert!(assigned > before);
    assert!(assigned <= world.change_cursor());

    world.assign_specific_id(second, Uuid::from_u128(7));
    let specific = world.entity_ids_changed_at();
    assert!(specific > assigned);

    world.lookup_by_id(Uuid::from_u128(7));
    assert_eq!(world.entity_ids_changed_at(), specific);
}

#[test]
fn the_archetype_of_an_entity_names_its_set_of_components() {
    let mut world = World::new();
    world.register_component::<crate::tags::Name>("Name");
    let with = world.spawn();
    let without = world.spawn();
    assert_eq!(world.archetype_of(with), world.archetype_of(without));

    world.add_component(with, crate::tags::Name::new("a"));
    assert_ne!(world.archetype_of(with), world.archetype_of(without));

    world.despawn(with);
    assert_eq!(world.archetype_of(with), None);
}
