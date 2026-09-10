use super::*;
use crate::graph::node::MotionMatchConfig;
use crate::motion_matching::database::{MotionDatabase, PoseFeature, TrajectoryFeature};

#[test]
fn pending_motion_query_replays_at_the_same_tick_without_its_worker() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    let mut graph = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .unwrap()
        .as_ref()
        .clone();
    let clip = graph.clip_references[0];
    let database = MotionDatabase {
        skeleton_id: graph.skeleton_id,
        clips: vec![clip.into()],
        pose_features: vec![PoseFeature::default()],
        trajectory_features: vec![TrajectoryFeature::default()],
        clip_indices: vec![0],
        clip_times: vec![0.5],
        tags: vec![0],
        tag_names: vec![],
        sample_rate: 30.0,
        frame_count: 1,
    };
    let database_id = AssetId::new();
    crate::test_assets::load(
        app.world.resource_mut::<AssetServer>(),
        database_id,
        &database,
    );
    graph.nodes = vec![
        GraphNode::MotionMatch {
            db_id: database_id,
            state_offset: 0,
            out: 0,
            config: MotionMatchConfig {
                pose_weight: 1.0,
                trajectory_weight: 1.0,
                query_rate: 3,
                inertialize_duration: 0.2,
                change_threshold: 0.0,
                async_queries: true,
            },
        },
        GraphNode::Output { input: 0 },
    ];
    graph.state_size = 16;
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded(graph));
    app.world
        .resource_mut::<MotionMatchLodConfig>()
        .lod0_query_rate = 3;
    let query_cursor = |app: &App| {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        f32::from_le_bytes(animator.graph_instance.state[2..6].try_into().unwrap())
    };
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(query_cursor(&app), 0.1);
    assert_eq!(
        app.world
            .get::<Animator3D>(entity)
            .unwrap()
            .graph_instance
            .runtime
            .pending_motion_queries
            .len(),
        1
    );
    let saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
    let mut saved = AnimationSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(query_cursor(&app), 0.2);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(query_cursor(&app), 0.3);
    let mut expected = Vec::new();
    for _ in 0..8 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        expected.push(
            AnimationSnapshot::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
        );
    }
    saved.restore(&mut app.world).unwrap();
    for _ in 0..2 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    for expected in expected {
        // Destroy every worker result. The saved simulation input must produce
        // the exact same pose, counters, events and next pending request.
        app.world.resource::<MotionMatchAsyncQueries>().clear();
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        assert_eq!(
            AnimationSnapshot::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
            expected
        );
    }
}
