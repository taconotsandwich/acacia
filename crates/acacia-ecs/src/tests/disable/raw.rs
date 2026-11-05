use acacia_core::ComponentTypeId;

use super::*;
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
fn entities_visit_every_live_entity() {
    let mut world = setup_world();
    let root = world.spawn();
    let child = world.spawn();
    world.set_parent(child, root);
    let lone = world.spawn();
    let disabled = world.spawn();
    world.set_active(disabled, false);
    world.set_active(root, false);

    assert_eq!(
        world.entities().collect::<Vec<_>>(),
        vec![root, child, lone, disabled]
    );
}

#[test]
fn tables_include_the_tables_of_disabled_entities() {
    let mut world = setup_world();
    world.spawn();
    let disabled = world.spawn();
    world.set_active(disabled, false);

    assert!(
        world
            .archetypes()
            .tables()
            .any(|table| table.has_component(ComponentTypeId::of::<Disabled>()))
    );
}

#[test]
fn rows_visit_inactive_rows_that_an_active_walk_skips_across_chunks() {
    let mut world = setup_positions();
    let inactive_root = world.spawn();
    let active_root = world.spawn();
    let inactive_count = CHANGE_CHUNK_ROWS + CHANGE_CHUNK_ROWS / 2;
    let mut children = Vec::new();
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
        children.push(child);
    }
    world.set_active(inactive_root, false);

    let table = world
        .archetypes()
        .tables()
        .find(|table| !table.is_empty() && table.has_component(ComponentTypeId::of::<Position>()))
        .expect("children share one table");
    let rows: Vec<(usize, Entity)> = table.rows().collect();
    assert_eq!(
        rows,
        children.iter().copied().enumerate().collect::<Vec<_>>()
    );

    let mut visited = Vec::new();
    world.for_each_component::<Position>(Active, |entity, _| visited.push(entity));
    assert_eq!(visited, active);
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
