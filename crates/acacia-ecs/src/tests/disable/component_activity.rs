use acacia_core::ComponentTypeId;
use alloc::boxed::Box;

use super::*;
use crate::ComponentActivityChange;
use crate::change_detection::ChangeReader;
use crate::component::{Health, Position};

fn setup() -> World {
    let mut world = setup_world();
    world.register_component::<Position>("Position");
    world.register_component::<Health>("Health");
    world
}

fn spawn(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, Position { x: 1.0, y: 2.0, z: 3.0 });
    world.add_component(entity, Health { hp: 1 });
    entity
}

fn reader(world: &World) -> ChangeReader {
    ChangeReader::from_cursor(world.change_cursor())
}

fn changes(world: &World, reader: &mut ChangeReader) -> Vec<ComponentActivityChange> {
    let read = world.change_read(reader);
    let mut changes: Vec<_> = world.iter_component_activity_changes(read).collect();
    changes.sort_by_key(|change| (change.entity, change.component));
    reader.commit(read);
    changes
}

fn change<T: 'static>(entity: Entity, active: bool) -> ComponentActivityChange {
    by_id(entity, ComponentTypeId::of::<T>(), active)
}

fn by_id(entity: Entity, component: ComponentTypeId, active: bool) -> ComponentActivityChange {
    ComponentActivityChange {
        entity,
        component,
        active,
    }
}

fn sorted(mut changes: Vec<ComponentActivityChange>) -> Vec<ComponentActivityChange> {
    changes.sort_by_key(|change| (change.entity, change.component));
    changes
}

#[test]
fn an_enable_bit_flip_reports_that_component_of_that_entity_once() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let _other = spawn(&mut world);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, false);
    assert_eq!(changes(&world, &mut reader), vec![change::<Position>(entity, false)]);
    assert!(changes(&world, &mut reader).is_empty());

    world.set_component_enabled::<Position>(entity, true);
    assert_eq!(changes(&world, &mut reader), vec![change::<Position>(entity, true)]);
    assert!(changes(&world, &mut reader).is_empty());
}

#[test]
fn writing_the_state_a_component_already_has_reports_nothing() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, true);

    assert!(changes(&world, &mut reader).is_empty());
}

#[test]
fn two_flips_in_one_window_report_the_state_at_its_end() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, false);
    world.set_component_enabled::<Position>(entity, true);

    assert_eq!(changes(&world, &mut reader), vec![change::<Position>(entity, true)]);
}

#[test]
fn a_flip_written_by_component_id_is_reported_for_a_dynamic_component() {
    let mut world = setup();
    let script = ComponentTypeId::next_dynamic();
    world
        .component_registry_mut()
        .register_typed_by_id::<()>(script, "Script");
    world.component_registry_mut().register_dynamic_enablement(script);
    let entity = world.spawn();
    world.add_boxed_component_by_id(entity, script, Box::new(())).unwrap();
    let mut reader = reader(&world);

    assert!(world.set_instance_enabled_by_id(entity, script, 0, false));

    assert_eq!(changes(&world, &mut reader), vec![by_id(entity, script, false)]);
}

#[test]
fn a_component_added_to_an_active_entity_is_reported_active() {
    let mut world = setup();
    let mut reader = reader(&world);

    let entity = spawn(&mut world);

    assert_eq!(
        changes(&world, &mut reader),
        sorted(vec![change::<Position>(entity, true), change::<Health>(entity, true)])
    );
}

#[test]
fn a_component_added_to_an_inactive_entity_is_reported_when_the_entity_turns_active() {
    let mut world = setup();
    let entity = world.spawn();
    world.set_active(entity, false);
    let mut reader = reader(&world);

    world.add_component(entity, Health { hp: 1 });
    assert!(changes(&world, &mut reader).is_empty());

    world.set_active(entity, true);
    assert_eq!(changes(&world, &mut reader), vec![change::<Health>(entity, true)]);
}

#[test]
fn an_entity_turning_inactive_reports_its_enabled_components_only() {
    let mut world = setup();
    let root = world.spawn();
    let child = spawn(&mut world);
    world.set_parent(child, root);
    world.set_component_enabled::<Position>(child, false);
    let mut reader = reader(&world);

    world.set_active(root, false);
    assert_eq!(changes(&world, &mut reader), vec![change::<Health>(child, false)]);

    world.set_active(root, true);
    assert_eq!(changes(&world, &mut reader), vec![change::<Health>(child, true)]);
}

#[test]
fn a_flip_on_an_inactive_entity_is_not_reported_and_is_read_when_it_turns_active() {
    let mut world = setup();
    let entity = spawn(&mut world);
    world.set_active(entity, false);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, false);
    assert!(changes(&world, &mut reader).is_empty());

    world.set_active(entity, true);
    assert_eq!(changes(&world, &mut reader), vec![change::<Health>(entity, true)]);
}

#[test]
fn a_flip_is_still_reported_after_the_entity_moved_to_another_table() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let neighbour = spawn(&mut world);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, false);
    world.set_component_enabled::<Health>(neighbour, false);
    world.remove_component::<Health>(entity);

    assert_eq!(
        changes(&world, &mut reader),
        sorted(vec![
            change::<Position>(entity, false),
            change::<Health>(neighbour, false)
        ])
    );
}

#[test]
fn a_despawned_entity_takes_its_flip_with_it_and_its_neighbours_keep_theirs() {
    let mut world = setup();
    let first = spawn(&mut world);
    let _second = spawn(&mut world);
    let last = spawn(&mut world);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(first, false);
    world.set_component_enabled::<Position>(last, false);
    world.despawn(first);

    assert_eq!(changes(&world, &mut reader), vec![change::<Position>(last, false)]);
}

#[test]
fn a_clone_reports_the_components_it_carries_with_their_enable_state() {
    let mut world = setup();
    let source = spawn(&mut world);
    world.set_component_enabled::<Position>(source, false);
    let mut reader = reader(&world);

    let cloned = world.clone_entity_recursive(source, None).expect("the source is alive");

    assert_eq!(
        changes(&world, &mut reader),
        sorted(vec![change::<Position>(cloned, false), change::<Health>(cloned, true)])
    );
}

#[test]
fn a_snapshot_reports_the_flips_its_source_had_not_yet_handed_out() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let mut reader = reader(&world);
    world.set_component_enabled::<Position>(entity, false);

    let snapshot = world.snapshot();
    let mut snapshot_reader = reader;

    assert_eq!(
        changes(&snapshot, &mut snapshot_reader),
        vec![change::<Position>(entity, false)]
    );
    assert_eq!(changes(&world, &mut reader), vec![change::<Position>(entity, false)]);
}

#[test]
fn an_extra_instance_reports_nothing() {
    let mut world = setup();
    let entity = spawn(&mut world);
    world.add_instance(entity, Position { x: 4.0, y: 5.0, z: 6.0 });
    let mut reader = reader(&world);

    assert!(world.set_instance_enabled_by_id(entity, ComponentTypeId::of::<Position>(), 1, false));

    assert!(changes(&world, &mut reader).is_empty());
}

#[test]
fn a_flip_far_down_a_table_is_found_past_the_settled_chunks() {
    let mut world = setup();
    let entities: Vec<Entity> = (0..200).map(|_| spawn(&mut world)).collect();
    let mut reader = reader(&world);

    world.set_component_enabled::<Health>(entities[3], false);
    world.set_component_enabled::<Health>(entities[64], false);
    world.set_component_enabled::<Position>(entities[199], false);

    assert_eq!(
        changes(&world, &mut reader),
        vec![
            change::<Health>(entities[3], false),
            change::<Health>(entities[64], false),
            change::<Position>(entities[199], false)
        ]
    );
}

fn inactive_changes(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let read = world.change_read(reader);
    let mut entities: Vec<_> = world.iter_inactive_enable_changes(read).collect();
    entities.sort_unstable();
    reader.commit(read);
    entities
}

#[test]
fn an_enable_bit_flipped_on_an_inactive_entity_names_that_entity_once() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let _active = spawn(&mut world);
    world.set_active(entity, false);
    let mut reader = reader(&world);
    assert!(inactive_changes(&world, &mut reader).is_empty());

    world.set_component_enabled::<Position>(entity, false);

    assert_eq!(inactive_changes(&world, &mut reader), [entity]);
    assert!(inactive_changes(&world, &mut reader).is_empty());
}

#[test]
fn an_enable_bit_flipped_on_an_active_entity_is_no_inactive_change() {
    let mut world = setup();
    let entity = spawn(&mut world);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, false);

    assert!(inactive_changes(&world, &mut reader).is_empty());
}

#[test]
fn an_inactive_flip_is_named_after_its_entity_moved_to_another_table() {
    let mut world = setup();
    let parent = world.spawn();
    let entity = spawn(&mut world);
    world.set_parent(entity, parent);
    world.set_active(parent, false);
    let mut reader = reader(&world);

    world.set_component_enabled::<Position>(entity, false);
    world.remove_component::<Health>(entity);

    assert_eq!(inactive_changes(&world, &mut reader), [entity]);
}

#[test]
fn a_component_put_back_on_an_inactive_entity_is_named() {
    let mut world = setup();
    let parent = world.spawn();
    let under_parent = spawn(&mut world);
    let itself = spawn(&mut world);
    world.set_parent(under_parent, parent);
    world.set_active(parent, false);
    world.set_active(itself, false);
    for entity in [under_parent, itself] {
        world.set_component_enabled::<Health>(entity, false);
    }
    let mut reader = reader(&world);

    for entity in [under_parent, itself] {
        world.remove_component::<Health>(entity);
        world.add_component(entity, Health { hp: 2 });
    }

    let mut expected = [under_parent, itself];
    expected.sort_unstable();
    assert_eq!(inactive_changes(&world, &mut reader), expected);
}
