use alloc::boxed::Box;

use acacia_core::ComponentTypeId;

use super::*;
use crate::component::{Health, Position};

fn position() -> Position {
    Position { x: 1.0, y: 2.0, z: 3.0 }
}

fn table_is_self_disabled(world: &World, entity: Entity) -> bool {
    let (archetype, _) = world.entity_location(entity).unwrap();
    world.archetypes().get(archetype).is_self_disabled()
}

#[test]
fn an_entity_gaining_and_losing_disabled_changes_what_its_table_says() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.insert(entity, position());
    let other = world.spawn();
    world.insert(other, position());
    assert!(world.is_active_in_hierarchy(entity));
    assert!(!table_is_self_disabled(&world, entity));

    world.set_active(entity, false);
    assert!(!world.is_active_in_hierarchy(entity));
    assert!(table_is_self_disabled(&world, entity));
    assert!(world.is_active_in_hierarchy(other));
    assert!(!table_is_self_disabled(&world, other));

    world.set_active(entity, true);
    assert!(world.is_active_in_hierarchy(entity));
    assert!(!table_is_self_disabled(&world, entity));
}

#[test]
fn a_snapshot_keeps_what_each_table_says() {
    let mut world = setup_world();
    let active = world.spawn();
    world.insert(active, position());
    let inactive = world.spawn();
    world.insert(inactive, position());
    world.set_active(inactive, false);

    let snapshot = world.snapshot();

    assert!(snapshot.is_active_in_hierarchy(active));
    assert!(!table_is_self_disabled(&snapshot, active));
    assert!(!snapshot.is_active_in_hierarchy(inactive));
    assert!(table_is_self_disabled(&snapshot, inactive));
}

#[test]
fn a_table_reached_by_an_archetype_move_says_whether_it_holds_disabled() {
    let mut world = setup_world();
    let entity = world.spawn();
    world.insert(entity, position());
    world.set_active(entity, false);

    world.insert(entity, Health { hp: 3 });
    assert!(!world.is_active_in_hierarchy(entity));
    assert!(table_is_self_disabled(&world, entity));

    world.remove::<Position>(entity);
    assert!(!world.is_active_in_hierarchy(entity));
    assert!(table_is_self_disabled(&world, entity));

    world.remove::<Disabled>(entity);
    assert!(world.is_active_in_hierarchy(entity));
    assert!(!table_is_self_disabled(&world, entity));
}

#[test]
fn disabled_added_and_removed_by_id_changes_what_the_table_says() {
    let mut world = setup_world();
    let disabled = ComponentTypeId::of::<Disabled>();
    let script = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_typed_by_id::<()>(script, "Script");
    let entity = world.spawn();
    world.add_boxed_component_by_id(entity, script, Box::new(())).unwrap();
    assert!(world.is_active_in_hierarchy(entity));
    assert!(!table_is_self_disabled(&world, entity));

    world
        .add_boxed_component_by_id(entity, disabled, Box::new(Disabled))
        .unwrap();
    assert!(!world.is_active_in_hierarchy(entity));
    assert!(table_is_self_disabled(&world, entity));

    assert_eq!(world.remove_component_by_id(entity, script), Ok(true));
    assert!(!world.is_active_in_hierarchy(entity));
    assert!(table_is_self_disabled(&world, entity));

    assert_eq!(world.remove_component_by_id(entity, disabled), Ok(true));
    assert!(world.is_active_in_hierarchy(entity));
    assert!(!table_is_self_disabled(&world, entity));
}
