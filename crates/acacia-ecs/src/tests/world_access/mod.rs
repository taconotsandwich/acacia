use super::*;

mod split;
mod typed_dynamic;

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "did not declare entity allocator write access")]
fn reserve_entity_requires_declared_allocator_write_access() {
    let mut world = World::new();
    let access = Access::new();
    let _debug_scope = debug_access_scope(&access);
    let cell = WorldAccess::from_world(&mut world);
    let _ = cell.reserve_entity();
}

#[cfg(debug_assertions)]
#[test]
fn reserve_entity_allows_declared_allocator_write_access() {
    let mut world = World::new();
    let mut access = Access::new();
    access.add_entity_allocator_write();
    access.add_world_structural_allocation_write();
    let _debug_scope = debug_access_scope(&access);
    let cell = WorldAccess::from_world(&mut world);
    let entity = cell.reserve_entity();
    assert!(world.is_alive(entity));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "did not declare world structural allocation write access")]
fn reserve_entity_requires_declared_structural_allocation_write_access() {
    let mut world = World::new();
    let mut access = Access::new();
    access.add_entity_allocator_write();
    let _debug_scope = debug_access_scope(&access);
    let cell = WorldAccess::from_world(&mut world);
    let _ = cell.reserve_entity();
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "did not declare entity allocator write access")]
fn release_reserved_entity_requires_declared_allocator_write_access() {
    let mut world = World::new();
    let entity = world.reserve_entity();
    let access = Access::new();
    let _debug_scope = debug_access_scope(&access);
    let cell = WorldAccess::from_world(&mut world);
    let _ = cell.release_reserved_entity(entity);
}

#[cfg(debug_assertions)]
#[test]
fn release_reserved_entity_allows_declared_allocator_write_access() {
    let mut world = World::new();
    let entity = world.reserve_entity();
    let mut access = Access::new();
    access.add_entity_allocator_write();
    access.add_world_structural_allocation_write();
    let _debug_scope = debug_access_scope(&access);
    let released = {
        let cell = WorldAccess::from_world(&mut world);
        cell.release_reserved_entity(entity)
    };
    assert!(released);
    world.materialize_reserved();
    assert!(!world.is_alive(entity));
}

#[test]
fn get_component_projects_typed_storage() {
    #[derive(Debug, PartialEq)]
    struct Position(i32);
    impl crate::Component for Position {
        const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

        fn name() -> &'static str {
            "Position"
        }
    }

    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Position(7));

    #[cfg(debug_assertions)]
    let mut access = Access::new();
    #[cfg(debug_assertions)]
    access.add_component_read(ComponentTypeId::of::<Position>());
    #[cfg(debug_assertions)]
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    assert_eq!(cell.get_component::<Position>(entity).as_deref(), Some(&Position(7)));
}

#[test]
fn component_row_mut_projects_mutable_storage() {
    #[derive(Debug, PartialEq)]
    struct Position(i32);
    impl crate::Component for Position {
        const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

        fn name() -> &'static str {
            "Position"
        }
    }

    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Position(7));

    #[cfg(debug_assertions)]
    let mut access = Access::new();
    #[cfg(debug_assertions)]
    access.add_component_write(ComponentTypeId::of::<Position>());
    #[cfg(debug_assertions)]
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    let mut row = cell
        .component_row_mut_by_id(entity, ComponentTypeId::of::<Position>())
        .expect("position must exist");
    assert!(!row.as_mut_ptr().is_null());
    drop(row);
    world.get_mut::<Position>(entity).expect("position must exist").0 = 9;
    assert_eq!(world.get::<Position>(entity).as_deref(), Some(&Position(9)));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "did not declare it in Access")]
fn inner_debug_access_scope_restores_outer_access() {
    struct Position;
    impl crate::Component for Position {
        const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

        fn name() -> &'static str {
            "Position"
        }
    }

    let component_id = ComponentTypeId::of::<Position>();
    let outer_access = Access::new();
    let mut inner_access = Access::new();
    inner_access.add_component_read(component_id);

    let _outer_scope = debug_access_scope(&outer_access);
    {
        let _inner_scope = debug_access_scope(&inner_access);
        assert_component_read(component_id);
    }

    assert_component_read(component_id);
}

// --- scoped exclusive component access ---

#[derive(Debug, PartialEq)]
struct Health(i32);

impl crate::Component for Health {
    const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

    fn name() -> &'static str {
        "Health"
    }
}

#[derive(Debug, PartialEq)]
struct Armor(i32);

impl crate::Component for Armor {
    const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

    fn name() -> &'static str {
        "Armor"
    }
}

fn health_world() -> (World, Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Health(7));
    world.insert(entity, Armor(1));
    (world, entity)
}

fn write_access(ids: &[ComponentTypeId]) -> Access {
    let mut access = Access::new();
    for id in ids {
        access.add_component_write(*id);
    }
    access
}

#[test]
fn with_component_mut_projects_value_and_returns_closure_result() {
    let (mut world, entity) = health_world();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&write_access(&[id]));

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_component_mut_by_id(entity, id, |mut slot| {
        let health = slot.typed_mut::<Health>().expect("health row");
        health.0 += 2;
        health.0
    });

    assert_eq!(result, Some(9));
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health(9)));
}

#[test]
fn with_component_mut_marks_row_changed() {
    let (mut world, entity) = health_world();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&write_access(&[id]));
    let reader = crate::ChangeReader::from_cursor(world.change_cursor());

    let cell = WorldAccess::from_world(&mut world);
    assert_eq!(cell.with_component_mut_by_id(entity, id, |_slot| ()), Some(()));

    let change = world
        .component_change_by_id(entity, id, world.change_read(&reader))
        .expect("health row");
    assert!(change.changed, "the scoped write must mark the row changed");
    assert!(!change.added, "an existing row is changed, not added");
}

#[test]
fn with_component_mut_missing_component_is_none() {
    let mut world = World::new();
    let entity = world.spawn();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&write_access(&[id]));

    let cell = WorldAccess::from_world(&mut world);
    let result: Option<()> = cell.with_component_mut_by_id(entity, id, |_slot| {
        unreachable!("the closure must not run without a component")
    });

    assert_eq!(result, None);
}

#[test]
fn with_component_mut_dead_entity_is_none() {
    let (mut world, entity) = health_world();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&write_access(&[id]));
    assert!(world.despawn(entity));

    let cell = WorldAccess::from_world(&mut world);
    let result: Option<()> = cell.with_component_mut_by_id(entity, id, |_slot| {
        unreachable!("the closure must not run for a dead entity")
    });

    assert_eq!(result, None);
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn nested_exclusive_borrow_inside_with_component_mut_panics() {
    let (mut world, entity) = health_world();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&write_access(&[id]));

    let cell = WorldAccess::from_world(&mut world);
    cell.with_component_mut_by_id(entity, id, |_slot| {
        let _ = cell.component_row_mut_by_id(entity, id);
    });
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already exclusively borrowed")]
fn nested_shared_borrow_inside_with_component_mut_panics() {
    let (mut world, entity) = health_world();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&write_access(&[id]));

    let cell = WorldAccess::from_world(&mut world);
    cell.with_component_mut_by_id(entity, id, |_slot| {
        drop(cell.get_component::<Health>(entity));
    });
}

#[test]
fn disjoint_column_inside_with_component_mut() {
    let (mut world, entity) = health_world();
    let health_id = ComponentTypeId::of::<Health>();
    let armor_id = ComponentTypeId::of::<Armor>();
    let _debug_scope = debug_access_scope(&write_access(&[health_id, armor_id]));

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_component_mut_by_id(entity, health_id, |mut slot| {
        let health = slot.typed_mut::<Health>().expect("health row");
        health.0 += 1;
        let armor = cell
            .with_component_mut_by_id(entity, armor_id, |mut slot| {
                let armor = slot.typed_mut::<Armor>().expect("armor row");
                armor.0 += 1;
                armor.0
            })
            .expect("armor row");
        (health.0, armor)
    });

    assert_eq!(result, Some((8, 2)));
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health(8)));
    assert_eq!(world.get::<Armor>(entity).as_deref(), Some(&Armor(2)));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "wrote component id")]
fn with_component_mut_requires_declared_write_access() {
    let (mut world, entity) = health_world();
    let id = ComponentTypeId::of::<Health>();
    let _debug_scope = debug_access_scope(&Access::new());

    let cell = WorldAccess::from_world(&mut world);
    cell.with_component_mut_by_id(entity, id, |_slot| ());
}
