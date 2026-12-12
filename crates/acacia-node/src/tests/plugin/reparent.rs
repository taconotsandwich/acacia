//! Ownership follows the hierarchy: a node placed under a new parent takes,
//! with its whole subtree, the parent's loaded file, or no file when the parent
//! has none; a node moved to the root keeps its own.

use acacia_ecs::command::{CommandQueue, Commands};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::world_access::WorldAccess;

use super::unload::{load_file, node_world, owner_of, runtime_node, unload};
use crate::plugin::loaded_node_system;
use crate::{LoadedNodeRegistry, loaded_node_id_for_root};

/// A node of one file placed under a node of another joins that file with its
/// subtree: it outlives its first file's unload and goes with the second's.
#[test]
fn a_node_moved_under_another_files_node_joins_that_file() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let grandchild = runtime_node(&mut world);
    world.set_parent(grandchild, file.child);
    assert_eq!(owner_of(&world, grandchild), Some(file.id));

    world.set_parent(file.child, other.root);

    for entity in [file.child, grandchild] {
        assert_eq!(owner_of(&world, entity), Some(other.id));
    }
    assert_eq!(owner_of(&world, file.root), Some(file.id));

    unload(&mut world, file.id);

    assert!(!world.is_alive(file.root));
    for entity in [file.child, grandchild] {
        assert!(world.is_alive(entity));
    }
    let parent = world.get_component::<Parent>(file.child).map(|parent| parent.0);
    assert_eq!(parent, Some(other.root));

    unload(&mut world, other.id);

    for entity in [other.root, other.child, file.child, grandchild] {
        assert!(!world.is_alive(entity));
    }
    assert!(world.resource::<LoadedNodeRegistry>().loaded_nodes().is_empty());
}

/// A node placed under a parent no file owns leaves its file with its subtree
/// and outlives the file's unload under that parent.
#[test]
fn a_node_moved_under_an_unowned_parent_leaves_its_file() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let holder = runtime_node(&mut world);
    let grandchild = runtime_node(&mut world);
    world.set_parent(grandchild, file.child);

    world.set_parent(file.child, holder);

    for entity in [file.child, grandchild] {
        assert_eq!(owner_of(&world, entity), None);
    }

    unload(&mut world, file.id);

    assert!(!world.is_alive(file.root));
    for entity in [holder, file.child, grandchild] {
        assert!(world.is_alive(entity));
    }
    let children = world
        .get_component::<Children>(holder)
        .map(|children| children.0.to_vec());
    assert_eq!(children, Some(vec![file.child]));
    assert!(!world.resource::<LoadedNodeRegistry>().is_loaded(file.id));
}

/// A node moved to the root keeps its file: it is not one of the file's
/// roots, the file stays loaded on its own roots, and the node goes when the
/// file unloads.
#[test]
fn a_node_moved_to_the_root_keeps_its_owner() {
    let mut world = node_world();
    let file = load_file(&mut world);

    world.remove_parent(file.child);

    assert!(world.get_component::<Parent>(file.child).is_none());
    assert_eq!(owner_of(&world, file.child), Some(file.id));
    assert_eq!(loaded_node_id_for_root(&world, file.child), None);
    loaded_node_system(&mut world);
    assert!(world.resource::<LoadedNodeRegistry>().is_loaded(file.id));

    unload(&mut world, file.id);

    assert!(!world.is_alive(file.child));
}

/// A file's root placed under another file's node takes its whole subtree
/// into that file. The file left with no root of its own is unloaded on the
/// next run of the system, with no unload requested: its entry goes and so
/// does its node left at the root, while the moved subtree stays until the
/// other file unloads.
#[test]
fn a_file_whose_last_root_moves_into_another_file_is_unloaded() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let spawned = runtime_node(&mut world);
    world.set_parent(spawned, file.child);
    let stray = runtime_node(&mut world);
    world.set_parent(stray, file.root);
    world.remove_parent(stray);

    world.set_parent(file.root, other.child);

    for entity in [file.root, file.child, spawned] {
        assert_eq!(owner_of(&world, entity), Some(other.id));
    }
    assert_eq!(owner_of(&world, stray), Some(file.id));
    assert_eq!(loaded_node_id_for_root(&world, file.root), None);

    loaded_node_system(&mut world);

    {
        let registry = world.resource::<LoadedNodeRegistry>();
        assert!(!registry.is_loaded(file.id));
        let other_roots = registry.get_node(other.id).map(|loaded| loaded.root_entities.clone());
        assert_eq!(other_roots, Some(vec![other.root]));
    }
    assert!(!world.is_alive(stray));
    for entity in [file.root, file.child, spawned] {
        assert!(world.is_alive(entity));
    }

    unload(&mut world, other.id);

    for entity in [other.root, file.root, file.child, spawned] {
        assert!(!world.is_alive(entity));
    }
}

/// A reparent a command defers moves the node's file when it applies.
#[test]
fn a_deferred_reparent_moves_the_node_into_the_parents_file() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let mut queue = CommandQueue::new();
    Commands::new(&mut queue, WorldAccess::from_world(&mut world)).set_parent(file.child, other.root);
    assert_eq!(owner_of(&world, file.child), Some(file.id));

    assert!(queue.apply(&mut world));

    assert_eq!(owner_of(&world, file.child), Some(other.id));
}
