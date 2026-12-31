use acacia_ecs::World;
use uuid::Uuid;

use super::*;
use crate::plugin::NodeDimension;
use crate::save::test_support::{Speed, setup_world};

fn speed_fields() -> Vec<acacia_api_desc::FieldDescriptor> {
    vec![acacia_api_desc::field_descriptor!(
        "value",
        "Value",
        acacia_api_desc::FieldType::F32
    )]
}

fn general(world: &mut World, id: u128) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, NodeDimension::General);
    world.add_component(entity, Speed { value: 1.0 });
    world.assign_specific_id(entity, Uuid::from_u128(id));
    entity
}

/// A world of two nodes that `NodeWatch` follows.
fn watched() -> (World, [Entity; 2], NodeWatch) {
    let mut world = setup_world();
    let mut registry = NodeComponentRegistry::new();
    registry.register_with_fields::<Speed>("Speed", speed_fields());
    world.insert_resource(registry);
    let nodes = [general(&mut world, 1), general(&mut world, 2)];
    let mut watch = NodeWatch::default();
    assert_eq!(watch.save_all(&world, &nodes).unwrap().len(), 2);
    (world, nodes, watch)
}

fn ids(changed: &ChangedNodes) -> Vec<u128> {
    changed.nodes.iter().map(|node| node.id.as_u128()).collect()
}

#[test]
fn a_watch_that_saved_nothing_has_no_changes_to_name() {
    let (world, _, _) = watched();

    assert_eq!(NodeWatch::default().save_changed(&world, Vec::new, &[]), None);
}

#[test]
fn a_settled_world_saves_nothing_and_is_not_listed_again() {
    let (world, _, mut watch) = watched();

    let changed = watch.save_changed(&world, || panic!("the tree did not change"), &[]);

    assert_eq!(changed, Some(ChangedNodes::default()));
}

#[test]
fn a_field_write_saves_the_node_only_when_it_is_named() {
    let (mut world, nodes, mut watch) = watched();
    world.get_component_mut::<Speed>(nodes[1]).unwrap().value = 5.0;

    let unnamed = watch.save_changed(&world, || nodes.to_vec(), &[]).unwrap();
    assert!(unnamed.nodes.is_empty(), "got {unnamed:?}");

    let missing = Uuid::from_u128(9);
    let named = watch
        .save_changed(&world, || nodes.to_vec(), &[Uuid::from_u128(2), missing])
        .unwrap();
    assert_eq!(ids(&named), [2]);
}

#[test]
fn a_write_is_saved_once() {
    let (mut world, nodes, mut watch) = watched();
    world.set_component_enabled::<Speed>(nodes[0], false);

    let first = watch.save_changed(&world, || nodes.to_vec(), &[]).unwrap();
    let second = watch.save_changed(&world, || nodes.to_vec(), &[]).unwrap();

    assert_eq!(ids(&first), [1]);
    assert_eq!(second, ChangedNodes::default());
}

#[test]
fn a_node_that_left_is_named_and_a_world_without_nodes_is_left_to_a_whole_save() {
    let (mut world, nodes, mut watch) = watched();
    world.despawn(nodes[0]);

    let changed = watch.save_changed(&world, || vec![nodes[1]], &[]).unwrap();
    assert!(changed.nodes.is_empty(), "got {changed:?}");
    assert_eq!(changed.removed, [Uuid::from_u128(1)]);

    world.despawn(nodes[1]);
    assert_eq!(watch.save_changed(&world, Vec::new, &[]), None);
    assert!(matches!(
        watch.save_all(&world, &[]),
        Err(NodeError::InvalidRootCount(0))
    ));
}

#[test]
fn an_id_given_to_a_node_the_world_already_had_brings_it() {
    let (mut world, nodes, mut watch) = watched();
    let late = world.spawn();
    world.add_component(late, NodeDimension::General);
    let entities = [nodes[0], nodes[1], late];
    let before = watch.save_changed(&world, || entities.to_vec(), &[]).unwrap();
    assert!(before.nodes.is_empty(), "a node without an id is not saved");

    world.assign_specific_id(late, Uuid::from_u128(3));

    let changed = watch.save_changed(&world, || entities.to_vec(), &[]).unwrap();
    assert_eq!(ids(&changed), [3]);
}

#[test]
fn a_component_registered_since_the_last_save_needs_a_whole_one() {
    let (mut world, nodes, mut watch) = watched();
    world
        .resource_mut::<NodeComponentRegistry>()
        .register_with_fields::<Speed>("Speed", speed_fields());

    assert_eq!(watch.save_changed(&world, || nodes.to_vec(), &[]), None);
}
