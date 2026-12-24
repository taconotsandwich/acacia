use super::mirror::body_mirror;
use super::motion_database::{database, motion_match};
use super::scene::{Scene, loaded_graph};
use super::*;

#[test]
fn bindings_follow_dependencies_as_they_load_and_reload() {
    let skeleton = body();
    let id = AssetId::new();
    let mut scene = Scene::new(server(&skeleton, id));
    let clip = crate::test_assets::load(&mut scene.server(), AssetId::new(), &animated_clip(id, 10, 0.0));
    let mapping = crate::test_assets::load(&mut scene.server(), AssetId::new(), &body_mirror());
    let database_id = AssetId::new();
    let mut graph = graph(id, clip.id());
    graph.nodes = vec![
        motion_match(database_id, 0),
        GraphNode::Mirror {
            input: 0,
            mirror_map_id: mapping.id(),
            out: 1,
        },
        GraphNode::Output { input: 1 },
    ];
    graph.state_size = 16;
    let graph = loaded_graph(graph);
    let entity = scene.spawn(&graph, id, 2);
    // The database is missing: the level binds from the loaded mirror map.
    scene.run();
    assert_eq!(scene.bones(entity), (0..9).collect::<Vec<_>>());
    assert_eq!(scene.bindings(), 1);
    // A database loading after the first frame adds its bones on the next.
    let loaded = crate::test_assets::load(
        &mut scene.server(),
        database_id,
        &database(id, &skeleton, clip.id(), vec![9]),
    );
    scene.run();
    assert_eq!(scene.bones(entity), (0..10).collect::<Vec<_>>());
    assert_eq!(scene.bindings(), 1);
    // A reload is a new asset, even though its id stays the same.
    assert!(acacia_loader::engine::handle_reload_with(
        &loaded,
        database(id, &skeleton, clip.id(), vec![1])
    ));
    scene.run();
    assert_eq!(scene.bones(entity), (0..9).collect::<Vec<_>>());
    assert_eq!(scene.bindings(), 1);
}
