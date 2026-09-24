use super::motion_replay::motion_scene;
use super::*;
use crate::motion_matching::async_query::MotionMatchQueryKey;
use crate::motion_matching::database::MotionDatabase;
use std::time::{Duration, Instant};

fn query_key(app: &App, entity: Entity) -> MotionMatchQueryKey {
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    let graph = animator.graph_instance.graph.get().unwrap();
    let GraphNode::MotionMatch {
        db_id,
        state_offset,
        ..
    } = graph.nodes[0]
    else {
        panic!("the motion scene's graph starts with its motion-matching node");
    };
    MotionMatchQueryKey {
        entity,
        database_id: db_id,
        state_offset,
    }
}

/// Spawn an animator like `template`'s whose node queries its own copy of the
/// template's database. Returns the animator and that database.
fn spawn_motion_animator(app: &mut App, template: Entity) -> (Entity, Arc<MotionDatabase>) {
    let mut animator = app.world.get::<Animator3D>(template).unwrap().clone();
    let mut graph = animator
        .graph_instance
        .graph
        .get()
        .unwrap()
        .as_ref()
        .clone();
    let database_id = AssetId::new();
    let GraphNode::MotionMatch { db_id, .. } = &mut graph.nodes[0] else {
        panic!("the motion scene's graph starts with its motion-matching node");
    };
    let template_id = std::mem::replace(db_id, database_id);
    let server = app.world.resource_mut::<AssetServer>();
    let copy = server
        .get_handle::<MotionDatabase>(template_id)
        .unwrap()
        .get()
        .unwrap();
    let database = crate::test_assets::load(server, database_id, copy.as_ref())
        .get()
        .unwrap();
    animator.set_graph_handle(loaded(graph));
    let skeleton = app.world.get::<SkeletonRef>(template).unwrap().clone();
    let entity = app.world.spawn();
    app.world.insert(entity, skeleton);
    app.world.insert(entity, animator);
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    (entity, database)
}

#[test]
fn removed_animators_release_their_motion_match_queries() {
    let (mut app, live, _) = motion_scene();
    let (despawned, despawned_database) = spawn_motion_animator(&mut app, live);
    let (stripped, stripped_database) = spawn_motion_animator(&mut app, live);
    let keys = [live, despawned, stripped].map(|entity| query_key(&app, entity));
    let has_slots = |app: &App| {
        let queries = app.world.resource::<MotionMatchAsyncQueries>();
        keys.map(|key| queries.has_slot(key))
    };
    let databases = [&despawned_database, &stripped_database];
    let unused = databases.map(Arc::strong_count);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    assert_eq!(has_slots(&app), [true; 3]);

    app.world.despawn(despawned);
    assert!(app.world.remove_component::<Animator3D>(stripped));
    // Not a query boundary: the live animator's request stays in flight.
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    assert_eq!(
        has_slots(&app),
        [true, false, false],
        "the live, despawned and animator-less entities' pending queries"
    );
    // Only the asset server and this test hold their databases once a worker
    // has skipped their cancelled jobs.
    let deadline = Instant::now() + Duration::from_secs(10);
    while databases.map(Arc::strong_count) != unused {
        assert!(
            Instant::now() < deadline,
            "a removed animator's motion database is still held"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
