use super::*;
use acacia_node::{LoadedNodeOwner, LoadedNodeRegistry, unload_node};

/// Play loads the world as the player loads its startup node: a loaded file
/// whose nodes carry its owner, which unloads like any other.
#[test]
fn play_loads_the_world_as_an_owned_file_that_unloads() {
    let project = no_package_project();
    let world = node_world_at(3.0);
    let file = world.header.id;
    let node = world.nodes[0].id;
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();

    let entity = {
        let session = backend.session.as_mut().unwrap();
        let live = &mut session.app.world;
        let entity = live.lookup_by_id(node).unwrap();
        let owner = live.get_component::<LoadedNodeOwner>(entity).map(|owner| owner.0);
        assert_eq!(owner, Some(file));
        let roots = live
            .resource::<LoadedNodeRegistry>()
            .get_node(file)
            .map(|loaded| loaded.root_entities.clone());
        assert_eq!(roots, Some(vec![entity]));
        assert!(unload_node(live, file));
        entity
    };
    backend.step(1).unwrap();

    let live = &backend.session.as_ref().unwrap().app.world;
    assert!(!live.is_alive(entity));
    assert!(!live.resource::<LoadedNodeRegistry>().is_loaded(file));
    backend.exit().unwrap();
}
