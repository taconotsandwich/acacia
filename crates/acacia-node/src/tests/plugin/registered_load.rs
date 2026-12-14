//! The registered load every scene host shares: the entities it spawns carry
//! the file's owner and the registry records the file, so it unloads.

use acacia_app::App;
use acacia_loader::AssetLoaderPlugin;

use super::unload::{node_world, owner_of, unload};
use super::{minimal_node_file, temp_node_path};
use crate::error::NodeError;
use crate::operation::NodeLoadOpState;
use crate::{LoadedNodeRegistry, NodePlugin, is_node_entity, load_node_async, load_registered_node_file};

/// A registered load owns what it spawns and records the file under the path
/// it names with the roots it spawned; loading the file again spawns nothing.
#[test]
fn a_registered_load_owns_its_nodes_and_records_the_file() {
    let mut world = node_world();
    let node_file = minimal_node_file("Registered");
    let id = node_file.header.id;

    let load = load_registered_node_file(&mut world, "registered.acacia", &node_file).unwrap();

    assert_eq!(load.node_id, id);
    assert_eq!(load.all_entities.len(), 1);
    for &entity in &load.all_entities {
        assert!(is_node_entity(&world, entity));
        assert_eq!(owner_of(&world, entity), Some(id));
    }
    {
        let registry = world.resource::<LoadedNodeRegistry>();
        let loaded = registry.get_node(id).unwrap();
        assert_eq!(loaded.name, "Registered");
        assert_eq!(loaded.path, "registered.acacia");
        assert_eq!(loaded.root_entities, load.root_entities);
    }

    let count = world.entities().count();
    let again = load_registered_node_file(&mut world, "again.acacia", &node_file);
    assert!(matches!(again, Err(NodeError::DuplicateNodeId(duplicate)) if duplicate == id));
    assert_eq!(world.entities().count(), count);

    unload(&mut world, id);

    assert!(!world.is_alive(load.root_entities[0]));
    assert!(!world.resource::<LoadedNodeRegistry>().is_loaded(id));
}

/// A world with no registry to record the file in fails the load with an
/// error before it spawns anything.
#[test]
fn a_registered_load_without_a_registry_spawns_nothing() {
    let mut world = node_world();
    assert!(world.remove_resource::<LoadedNodeRegistry>().is_some());
    let count = world.entities().count();

    let load = load_registered_node_file(&mut world, "registered.acacia", &minimal_node_file("Unregistered"));

    assert!(matches!(load, Err(NodeError::LoadedNodeRegistryMissing)));
    assert_eq!(world.entities().count(), count);
}

fn activate(app: &mut App, path: &str) -> crate::NodeLoadOperation {
    let op = load_node_async(&mut app.world, path);
    app.update();
    assert!(op.allow_activation());
    app.update();
    op
}

/// An activated asynchronous load is a registered load of the file it read:
/// the operation completes with the file's id and leaves the registry, and a
/// second load of the same file fails.
#[test]
fn an_activated_async_load_is_a_registered_load() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(NodePlugin);
    let path = temp_node_path("async_registered");
    let node_file = minimal_node_file("Async Registered");
    let id = node_file.header.id;
    std::fs::write(&path, crate::binary::write::write_binary(&node_file).unwrap()).unwrap();
    let path_text = path.to_str().unwrap();

    let op = activate(&mut app, path_text);

    assert_eq!(op.state(), NodeLoadOpState::Complete);
    assert_eq!(op.node_id(), Some(id));
    let root = {
        let registry = app.world.resource::<LoadedNodeRegistry>();
        assert!(registry.operations().is_empty());
        let loaded = registry.get_node(id).unwrap();
        assert_eq!(loaded.path, path_text);
        assert_eq!(loaded.root_entities.len(), 1);
        loaded.root_entities[0]
    };
    assert_eq!(owner_of(&app.world, root), Some(id));

    let again = activate(&mut app, path_text);

    assert_eq!(again.state(), NodeLoadOpState::Failed);
    assert!(app.world.resource::<LoadedNodeRegistry>().operations().is_empty());
    std::fs::remove_file(path).unwrap();
}
