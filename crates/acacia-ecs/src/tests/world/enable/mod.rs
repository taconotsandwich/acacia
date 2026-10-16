#![expect(
    clippy::disallowed_methods,
    reason = "these tests pin the ECS enable state itself"
)]

use super::*;
mod capability;
use crate::component::{Health, Position, Velocity};

fn position() -> Position {
    Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    }
}

fn setup() -> World {
    let mut world = World::new();
    world.register_clonable_component::<Position>("Position");
    world.register_clonable_component::<Velocity>("Velocity");
    world.register_clonable_component::<Health>("Health");
    world
}

#[test]
fn components_start_enabled_and_toggle_in_place() {
    let mut world = setup();
    let entity = world.spawn();
    world.add_component(entity, position());
    assert!(world.is_component_enabled::<Position>(entity));

    assert!(world.set_component_enabled::<Position>(entity, false));
    assert!(!world.is_component_enabled::<Position>(entity));
    assert_eq!(world.get::<Position>(entity).as_deref(), Some(&position()));

    assert!(world.set_component_enabled::<Position>(entity, true));
    assert!(world.is_component_enabled::<Position>(entity));
}

#[test]
fn a_missing_component_is_neither_enabled_nor_toggled() {
    let mut world = setup();
    let entity = world.spawn();
    assert!(!world.set_component_enabled::<Position>(entity, false));
    assert!(!world.is_component_enabled::<Position>(entity));

    world.despawn(entity);
    assert!(!world.set_component_enabled::<Position>(entity, true));
}

#[test]
fn enable_state_follows_the_row_through_archetype_moves() {
    let mut world = setup();
    let entity = world.spawn();
    world.add_component(entity, position());
    world.set_component_enabled::<Position>(entity, false);

    world.add_component(entity, Health { hp: 3 });
    assert!(!world.is_component_enabled::<Position>(entity));
    assert!(world.is_component_enabled::<Health>(entity));

    world.remove::<Health>(entity);
    assert!(!world.is_component_enabled::<Position>(entity));
}

#[test]
fn enable_state_follows_a_row_swapped_into_a_freed_slot() {
    let mut world = setup();
    let first = world.spawn();
    world.add_component(first, position());
    let last = world.spawn();
    world.add_component(last, position());
    world.set_component_enabled::<Position>(last, false);

    world.despawn(first);

    assert!(!world.is_component_enabled::<Position>(last));
}

#[test]
fn a_readded_component_starts_enabled() {
    let mut world = setup();
    let entity = world.spawn();
    world.add_component(entity, position());
    world.set_component_enabled::<Position>(entity, false);

    world.remove::<Position>(entity);
    world.add_component(entity, position());

    assert!(world.is_component_enabled::<Position>(entity));
}

#[test]
fn each_instance_has_its_own_enable_state() {
    let mut world = setup();
    let entity = world.spawn();
    let position_id = ComponentTypeId::of::<Position>();
    world.add_instance(entity, position());
    world.add_instance(entity, position());
    world.add_instance(entity, position());

    assert!(world.set_instance_enabled_by_id(entity, position_id, 2, false));
    assert!(world.is_instance_enabled_by_id(entity, position_id, 0));
    assert!(world.is_instance_enabled_by_id(entity, position_id, 1));
    assert!(!world.is_instance_enabled_by_id(entity, position_id, 2));
    assert!(!world.set_instance_enabled_by_id(entity, position_id, 3, false));

    // Removing extra 0 swaps the last extra (instance 2) into its place.
    assert!(world.remove_instance::<Position>(entity, 0));
    assert!(!world.is_instance_enabled_by_id(entity, position_id, 1));
    assert!(!world.is_instance_enabled_by_id(entity, position_id, 2));
}

#[test]
fn snapshots_keep_enable_state() {
    let mut world = setup();
    let entity = world.spawn();
    let position_id = ComponentTypeId::of::<Position>();
    world.add_instance(entity, position());
    world.add_instance(entity, position());
    world.set_component_enabled::<Position>(entity, false);
    world.set_instance_enabled_by_id(entity, position_id, 1, false);

    let snapshot = world.snapshot();

    assert!(!snapshot.is_component_enabled::<Position>(entity));
    assert!(!snapshot.is_instance_enabled_by_id(entity, position_id, 1));
}

#[test]
fn cloning_preserves_each_components_enable_state() {
    let mut world = setup();
    let source = world.spawn();
    world.add_component(source, position());
    world.add_component(source, Health { hp: 4 });
    world.set_component_enabled::<Position>(source, false);

    let cloned = world.clone_single_entity(
        source,
        &[
            ComponentTypeId::of::<Position>(),
            ComponentTypeId::of::<Health>(),
        ],
    );

    assert!(!world.is_component_enabled::<Position>(cloned));
    assert!(world.is_component_enabled::<Health>(cloned));
    assert_eq!(world.get::<Position>(cloned).as_deref(), Some(&position()));
}

#[test]
fn cloning_copies_every_instance_with_its_enable_state() {
    let mut world = setup();
    let source = world.spawn();
    let position_id = ComponentTypeId::of::<Position>();
    let instances = [
        position(),
        Position {
            x: 4.0,
            y: 5.0,
            z: 6.0,
        },
        Position {
            x: 7.0,
            y: 8.0,
            z: 9.0,
        },
    ];
    for instance in instances {
        world.add_instance(source, instance);
    }
    world.set_instance_enabled_by_id(source, position_id, 1, false);

    let cloned = world
        .clone_entity_recursive(source, None)
        .expect("the source is alive");

    let mut copied = Vec::new();
    world.for_each_instance_of::<Position>(cloned, |instance| copied.push(*instance));
    assert_eq!(copied, instances);
    assert!(world.is_instance_enabled_by_id(cloned, position_id, 0));
    assert!(!world.is_instance_enabled_by_id(cloned, position_id, 1));
    assert!(world.is_instance_enabled_by_id(cloned, position_id, 2));
}
