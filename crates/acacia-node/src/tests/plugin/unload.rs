//! Unloading a loaded file: which entities go with it.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::hierarchy::Children;
use uuid::Uuid;

use crate::plugin::loaded_node_system;
use crate::{
    LoadedNode, LoadedNodeOwner, LoadedNodeRegistry, NodeDimension, create_node, ensure_node_runtime, unload_node,
};

/// A loaded file of two nodes, `child` under `root`, both owned by `id`.
struct LoadedFile {
    id: Uuid,
    root: Entity,
    child: Entity,
}

fn node_world() -> World {
    let mut world = World::new();
    ensure_node_runtime(&mut world);
    world
}

fn runtime_node(world: &mut World) -> Entity {
    create_node(world, NodeDimension::General)
}

/// Tag a fresh two-node tree as one loaded file, as the load sites do.
fn load_file(world: &mut World) -> LoadedFile {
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

fn unload(world: &mut World, id: Uuid) {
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

#[test]
fn unload_detaches_a_node_of_the_file_from_a_parent_outside_it() {
    let mut world = node_world();
    let file = load_file(&mut world);
    let holder = runtime_node(&mut world);
    world.set_parent(file.child, holder);

    unload(&mut world, file.id);

    assert!(!world.is_alive(file.child));
    assert!(world.is_alive(holder));
    assert!(world.get_component::<Children>(holder).is_none());
}
