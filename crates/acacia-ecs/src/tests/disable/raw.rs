use acacia_core::ComponentTypeId;

use super::*;
use crate::archetype::ArchetypeTable;
use crate::change_detection::CHANGE_CHUNK_ROWS;
use crate::component::Position;
use crate::query::policy::IncludeInactive;

fn position(x: f32) -> Position {
    Position { x, y: 0.0, z: 0.0 }
}

fn setup_positions() -> World {
    let mut world = setup_world();
    world.register_component::<Position>("Position");
    world
}

fn sorted(mut entities: Vec<Entity>) -> Vec<Entity> {
    entities.sort();
    entities
}

#[test]
fn entities_under_active_skip_self_and_inherited_inactive() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);
    let lone = world.spawn();
    let disabled = world.spawn();
    world.set_active(disabled, false);
    world.set_active(root, false);

    assert_eq!(world.entities(Active).collect::<Vec<_>>(), vec![lone]);
    assert_eq!(
        world.entities(IncludeInactive).collect::<Vec<_>>(),
        vec![root, child, lone, disabled]
    );
}

#[test]
fn tables_under_active_skip_tables_of_disabled_entities() {
    let mut world = setup_world();
    world.spawn();
    let disabled = world.spawn();
    world.set_active(disabled, false);
    let is_disabled_table =
        |table: &ArchetypeTable| table.has_component(ComponentTypeId::of::<Disabled>());

    assert!(!world.archetypes().tables(Active).any(is_disabled_table));
    assert!(world
        .archetypes()
        .tables(IncludeInactive)
        .any(is_disabled_table));
}

#[test]
fn rows_under_active_skip_inactive_rows_across_chunks() {
    let mut world = setup_positions();
    let inactive_root = world.spawn();
    let active_root = world.spawn();
    let inactive_count = CHANGE_CHUNK_ROWS + CHANGE_CHUNK_ROWS / 2;
    let mut active = Vec::new();
    for index in 0..inactive_count + CHANGE_CHUNK_ROWS {
        let child = world.spawn();
        world.add_component(child, position(index as f32));
        if index < inactive_count {
            world.set_parent(child, inactive_root);
        } else {
            world.set_parent(child, active_root);
            active.push(child);
        }
    }
    world.set_active(inactive_root, false);

    let table = world
        .archetypes()
        .tables(IncludeInactive)
        .find(|table| !table.is_empty() && table.has_component(ComponentTypeId::of::<Position>()))
        .expect("children share one table");
    let rows: Vec<(usize, Entity)> = table.rows(Active).collect();

    assert_eq!(
        rows.iter().map(|&(_, entity)| entity).collect::<Vec<_>>(),
        active
    );
    assert!(rows.iter().all(|&(row, _)| row >= inactive_count));
    assert_eq!(
        table.rows(IncludeInactive).count(),
        inactive_count + CHANGE_CHUNK_ROWS
    );
}

#[test]
fn component_visitors_follow_the_policy() {
    let mut world = setup_positions();
    let active = world.spawn();
    world.add_component(active, position(1.0));
    let disabled = world.spawn();
    world.add_component(disabled, position(2.0));
    world.set_active(disabled, false);
    let root = world.spawn();
    let child = world.spawn();
    world.add_component(child, position(3.0));
    world.add_instance(child, position(4.0));
    world.set_parent(child, root);
    world.set_active(root, false);

    let mut components = Vec::new();
    world.for_each_component::<Position>(Active, |entity, _| components.push(entity));
    assert_eq!(components, vec![active]);
    components.clear();
    world.for_each_component::<Position>(IncludeInactive, |entity, _| components.push(entity));
    assert_eq!(sorted(components), vec![active, disabled, child]);

    let mut instances = Vec::new();
    world.for_each_instance::<Position>(Active, |_, value| instances.push(value.x));
    assert_eq!(instances, vec![1.0]);
    instances.clear();
    world.for_each_instance::<Position>(IncludeInactive, |_, value| instances.push(value.x));
    instances.sort_by(f32::total_cmp);
    assert_eq!(instances, vec![1.0, 2.0, 3.0, 4.0]);
}
