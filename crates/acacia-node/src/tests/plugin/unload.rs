//! Unloading a loaded file: which entities go with it, copies of its nodes
//! among them.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::hierarchy::Children;
use uuid::Uuid;

use crate::plugin::loaded_node_system;
use crate::{
    LoadedNode, LoadedNodeOwner, LoadedNodeRegistry, NodeDimension, create_node, ensure_node_runtime, is_node_entity,
    loaded_node_id_for_root, unload_node,
};

/// A loaded file of two nodes, `child` under `root`, both owned by `id`.
pub(super) struct LoadedFile {
    pub(super) id: Uuid,
    pub(super) root: Entity,
    pub(super) child: Entity,
}

pub(super) fn node_world() -> World {
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    world
}

pub(super) fn runtime_node(world: &mut World) -> Entity {
    create_node(world, NodeDimension::General)
}

/// Tag a fresh two-node tree as one loaded file, as the load sites do.
pub(super) fn load_file(world: &mut World) -> LoadedFile {
    let id = Uuid::new_v4();
    let root = runtime_node(world);
    let child = runtime_node(world);
    world.set_parent(child, root);
    for entity in [root, child] {
        world.add_component(entity, LoadedNodeOwner(id));
    }
    world.resource_mut::<LoadedNodeRegistry>().register_node(LoadedNode {
        node_id: id,
        name: "File".into(),
        path: "file.acacia".into(),
        root_entities: vec![root],
    });
    LoadedFile { id, root, child }
}

pub(super) fn unload(world: &mut World, id: Uuid) {
    assert!(unload_node(world, id));
    loaded_node_system(world);
}

#[test]
fn unload_takes_each_node_of_the_file_with_its_subtree() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let spawned = runtime_node(&mut world);
    let spawned_child = runtime_node(&mut world);
    world.set_parent(spawned, file.child);
    world.set_parent(spawned_child, spawned);
    world.set_parent(other.root, file.root);
    let unrelated = runtime_node(&mut world);

    unload(&mut world, file.id);

    for (entity, what) in [
        (file.root, "the file's root"),
        (file.child, "the file's child"),
        (spawned, "a runtime node under the file's child"),
        (spawned_child, "a runtime node under that runtime node"),
        (other.root, "another file's root under the file's root"),
        (other.child, "that root's child"),
    ] {
        assert!(!world.is_alive(entity), "{what} outlived the unload");
    }
    assert!(world.is_alive(unrelated));
    assert!(!world.resource::<LoadedNodeRegistry>().is_loaded(file.id));
}

/// A node a script tags as the file's while it sits under a parent outside the
/// file goes with the file and leaves that parent.
#[test]
fn unload_detaches_a_node_of_the_file_from_a_parent_outside_it() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let holder = runtime_node(&mut world);
    world.set_parent(file.child, holder);
    world.add_component(file.child, LoadedNodeOwner(file.id));

    unload(&mut world, file.id);

    assert!(!world.is_alive(file.child));
    assert!(world.is_alive(holder));
    assert!(world.get_component::<Children>(holder).is_none());
}

pub(super) fn owner_of(world: &World, entity: Entity) -> Option<Uuid> {
    world.get_component::<LoadedNodeOwner>(entity).map(|owner| owner.0)
}

fn with_descendants(world: &World, roots: &[Entity]) -> Vec<Entity> {
    roots
        .iter()
        .flat_map(|&root| core::iter::once(root).chain(world.collect_descendants(root)))
        .collect()
}

/// The copies a clone makes at the root, whether a script clones a node, the
/// editor duplicates it or a deferred instantiate lands on a reserved root,
/// belong to the source's file and go when it unloads. A copy placed under a
/// parent takes that parent's file instead, as any node placed there does.
#[test]
fn unload_takes_the_copies_of_the_file_nodes() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let holder = runtime_node(&mut world);
    let unparented = world.clone_entity_recursive(file.root, None).unwrap();
    let reserved = world.reserve_entity();
    let instantiated = world.clone_entity_recursive_into(file.root, reserved).unwrap();
    let under_other = world.clone_entity_recursive(file.root, Some(other.root)).unwrap();
    let under_holder = world.clone_entity_recursive(file.root, Some(holder)).unwrap();
    let copies = with_descendants(&world, &[unparented, instantiated]);
    let others = with_descendants(&world, &[under_other]);
    let unowned = with_descendants(&world, &[under_holder]);
    assert_eq!((copies.len(), others.len(), unowned.len()), (4, 2, 2));
    for &copy in &copies {
        assert_eq!(owner_of(&world, copy), Some(file.id));
    }
    for &copy in &others {
        assert_eq!(owner_of(&world, copy), Some(other.id));
    }
    for &copy in &unowned {
        assert_eq!(owner_of(&world, copy), None);
    }

    unload(&mut world, file.id);

    for copy in copies {
        assert!(!world.is_alive(copy));
    }
    for copy in others.iter().chain(&unowned) {
        assert!(world.is_alive(*copy));
    }
    assert!(world.is_alive(holder));

    unload(&mut world, other.id);

    for copy in others {
        assert!(!world.is_alive(copy));
    }
    for copy in unowned {
        assert!(world.is_alive(copy));
    }
}

#[test]
fn a_copy_of_a_loaded_root_is_not_a_loaded_root() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let copy = world.clone_entity_recursive(file.root, None).unwrap();

    assert_eq!(loaded_node_id_for_root(&world, file.root), Some(file.id));
    assert!(is_node_entity(&world, copy));
    assert_eq!(loaded_node_id_for_root(&world, copy), None);
}

/// An unload that takes every root of another file leaves nothing of that
/// file to keep a record of, so the other file is unloaded too: its entry goes
/// and so does any node of it that was parented elsewhere, with whatever that
/// node in turn takes. A node placed under another file's node joins that
/// file, so the moved nodes here are tagged back with their own files, as a
/// script may do.
#[test]
fn an_unload_that_takes_every_root_of_another_file_unloads_that_file() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let third = load_file(&mut world);
    let holder = runtime_node(&mut world);
    world.set_parent(other.root, file.root);
    world.set_parent(other.child, holder);
    world.set_parent(third.root, other.child);
    for (entity, id) in [
        (other.root, other.id),
        (other.child, other.id),
        (third.root, third.id),
        (third.child, third.id),
    ] {
        world.add_component(entity, LoadedNodeOwner(id));
    }

    unload(&mut world, file.id);

    assert!(world.resource::<LoadedNodeRegistry>().loaded_nodes().is_empty());
    for entity in [other.root, other.child, third.root, third.child] {
        assert!(!world.is_alive(entity));
    }
    assert!(world.is_alive(holder));
}

/// A file that loses some roots, here one moved into another file that then
/// unloads, drops those roots from its entry and stays loaded with the rest.
#[test]
fn an_unload_leaves_another_file_its_live_roots() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let other = load_file(&mut world);
    let kept = runtime_node(&mut world);
    world.add_component(kept, LoadedNodeOwner(other.id));
    world.resource_mut::<LoadedNodeRegistry>().register_node(LoadedNode {
        node_id: other.id,
        name: "Two roots".into(),
        path: "two-roots.acacia".into(),
        root_entities: vec![other.root, kept],
    });
    world.set_parent(other.root, file.root);

    unload(&mut world, file.id);

    let roots = world
        .resource::<LoadedNodeRegistry>()
        .get_node(other.id)
        .map(|loaded| loaded.root_entities.clone());
    assert_eq!(roots, Some(vec![kept]));
    assert!(world.is_alive(kept));
    assert_eq!(loaded_node_id_for_root(&world, kept), Some(other.id));
}

/// A file whose last root dies some other way, here with a destroyed parent,
/// is unloaded on the next run of the system, with no unload requested
/// anywhere: its entry goes and so does its node moved elsewhere. The parent is
/// a copy of the file's node, so the root under it stays the file's.
#[test]
fn a_file_whose_last_root_dies_with_its_parent_is_unloaded() {
    let mut world = node_world();
    let file = load_file(&mut world);
    world.remove_parent(file.child);
    let parent = world.clone_entity_recursive(file.child, None).unwrap();
    world.set_parent(file.root, parent);
    assert_eq!(loaded_node_id_for_root(&world, file.root), Some(file.id));
    world.despawn_recursive(parent);
    assert!(!world.is_alive(file.root));

    loaded_node_system(&mut world);

    assert!(!world.resource::<LoadedNodeRegistry>().is_loaded(file.id));
    assert!(!world.is_alive(file.child));
}
